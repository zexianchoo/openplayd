//! Deadlines and ordering for native plaintext control. The caller decides
//! admission. Nothing here listens, authorizes or performs cryptography.
use crate::control::native::{Accepts, Decoder, Echo, Request, Response};
use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};

/// Time for one whole request, header and body, from its first byte.
pub const REQUEST_LIMIT: Duration = super::TIMEOUT;
/// Longest pause between requests, long enough for a person to enter a PIN.
pub const MAX_IDLE: Duration = Duration::from_secs(300);

/// Writes everything or fails by the deadline, however slowly the peer reads.
pub fn write_by(socket: &mut TcpStream, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        socket.set_write_timeout(Some(remaining))?;
        // The OS timeout restarts whenever the peer frees space, so one large
        // write could outlast the deadline. Small ones let us recheck it.
        match socket.write(&bytes[..bytes.len().min(4096)]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => bytes = &bytes[count..],
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub struct NativeControl {
    socket: TcpStream,
    decoder: Decoder,
    unanswered: Option<Echo>,
    request_limit: Duration,
    closes_at: Instant,
}

impl NativeControl {
    /// Nothing is read or written after `closes_at`, even mid-request.
    pub fn new(socket: TcpStream, closes_at: Instant) -> Self {
        Self {
            socket,
            decoder: Decoder::default(),
            unanswered: None,
            request_limit: REQUEST_LIMIT,
            closes_at,
        }
    }

    /// Also reads `HTTP/1.1` requests.
    #[cfg_attr(
        not(feature = "direct"),
        allow(dead_code, reason = "only direct playback senders use it")
    )]
    pub fn accepting_http(mut self) -> Self {
        self.decoder = Decoder::accepting(Accepts {
            http: true,
            ..Accepts::default()
        });
        self
    }

    /// Wait for one request. `None` is a clean EOF between requests. A refused
    /// request has already been answered when this returns `InvalidData`. Drop
    /// the connection on any error except `InvalidInput`, which means the
    /// previous request still needs a reply.
    pub fn receive(&mut self, idle: Duration) -> io::Result<Option<Request>> {
        if self.unanswered.is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let waiting = Instant::now();
        // Read-ahead from the previous request already started this one.
        let mut started = (!self.decoder.is_empty()).then_some(waiting);
        let mut chunk = [0; 4096];
        loop {
            let open = self.closes_at.saturating_duration_since(Instant::now());
            if open.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match self.decoder.next_request() {
                Ok(Some(request)) => {
                    self.unanswered = Some(request.echo.clone());
                    return Ok(Some(request));
                }
                Ok(None) => {}
                Err(reject) => {
                    let reply = Response::empty(reject.status).encode(&reject.echo);
                    self.write(&reply)?;
                    let _ = self.socket.shutdown(Shutdown::Both);
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            let (since, limit) = match started {
                Some(first_byte) => (first_byte, self.request_limit),
                None => (waiting, idle.min(MAX_IDLE)),
            };
            let remaining = limit.saturating_sub(since.elapsed()).min(open);
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.socket.set_read_timeout(Some(remaining))?;
            match self.socket.read(&mut chunk) {
                Ok(0) if started.is_none() => return Ok(None),
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => {
                    started.get_or_insert_with(Instant::now);
                    self.decoder.push(&chunk[..count]);
                }
                // Recheck the deadline: a wakeup can be early or interrupted.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Answer the request last returned by `receive`.
    pub fn reply(&mut self, response: &Response) -> io::Result<()> {
        let echo = self.unanswered.take().ok_or(io::ErrorKind::InvalidInput)?;
        self.write(&response.encode(&echo))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let deadline = self.closes_at.min(Instant::now() + REQUEST_LIMIT);
        write_by(&mut self.socket, bytes, deadline)
    }

    /// Give up the socket once the final plaintext reply is out. Fails, closing
    /// the connection, if a request is unanswered or more plaintext arrived.
    pub fn into_encrypted(self) -> io::Result<TcpStream> {
        if self.unanswered.is_some() || !self.decoder.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(self.socket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::native::{MediaType, Route, Status};
    use std::{net::TcpListener, thread};

    const IDLE: Duration = Duration::from_secs(5);
    const INFO: &[u8] = b"GET /info RTSP/1.0\r\nCSeq: 1\r\n\r\n";
    const VERIFY: &[u8] = b"POST /pair-verify RTSP/1.0\r\nCSeq: 02\r\nContent-Type: application/octet-stream\r\nContent-Length: 3\r\n\r\nabc";

    fn pair() -> (TcpStream, NativeControl) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.set_read_timeout(Some(IDLE)).unwrap();
        let server = NativeControl::new(listener.accept().unwrap().0, Instant::now() + MAX_IDLE);
        (client, server)
    }

    fn rest(mut client: TcpStream) -> String {
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn answers_in_order_then_hands_over_the_socket() {
        let (mut client, mut server) = pair();
        client.write_all(&[INFO, VERIFY].concat()).unwrap();
        assert_eq!(server.receive(IDLE).unwrap().unwrap().route, Route::Info);
        // A second read before the reply would allow replies out of order.
        assert!(server.receive(IDLE).is_err());
        server
            .reply(&Response::with_body(
                Status::Ok,
                MediaType::BinaryPlist,
                b"x".into(),
            ))
            .unwrap();
        let request = server.receive(IDLE).unwrap().unwrap();
        assert_eq!(
            (request.route, &request.body[..]),
            (Route::PairVerify, &b"abc"[..])
        );
        server.reply(&Response::empty(Status::Ok)).unwrap();
        assert!(server.reply(&Response::empty(Status::Ok)).is_err());

        // Bytes sent after the switch belong to the caller, not this parser.
        client.write_all(b"sealed").unwrap();
        let mut socket = server.into_encrypted().unwrap();
        let mut sealed = [0; 6];
        socket.read_exact(&mut sealed).unwrap();
        assert_eq!(&sealed, b"sealed");
        drop(socket);
        assert_eq!(
            rest(client),
            "RTSP/1.0 200 OK\r\nCSeq: 1\r\nContent-Type: application/x-apple-binary-plist\r\nContent-Length: 1\r\n\r\nxRTSP/1.0 200 OK\r\nCSeq: 02\r\nContent-Length: 0\r\n\r\n"
        );
    }

    #[test]
    fn switch_refuses_pipelined_plaintext_and_unanswered_requests() {
        let (mut client, mut server) = pair();
        client.write_all(&[VERIFY, b"G"].concat()).unwrap();
        server.receive(IDLE).unwrap().unwrap();
        server.reply(&Response::empty(Status::Ok)).unwrap();
        assert!(server.into_encrypted().is_err());

        let (mut client, mut server) = pair();
        client.write_all(VERIFY).unwrap();
        server.receive(IDLE).unwrap().unwrap();
        assert!(server.into_encrypted().is_err());
    }

    #[test]
    fn refusal_is_answered_once_and_closes() {
        let (mut client, mut server) = pair();
        client
            .write_all(b"POST /pair-setup RTSP/1.0\r\nCSeq: 3\r\nContent-Type: application/octet-stream\r\nContent-Length: 4097\r\n\r\n")
            .unwrap();
        let error = server.receive(IDLE).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(server.receive(IDLE).is_err());
        assert_eq!(
            rest(client),
            "RTSP/1.0 413 Request Entity Too Large\r\nCSeq: 3\r\nContent-Length: 0\r\n\r\n"
        );
    }

    #[test]
    fn partial_reads_do_not_extend_the_request_deadline() {
        let (mut client, mut server) = pair();
        server.request_limit = Duration::from_millis(200);
        let sender = thread::spawn(move || {
            // Stops on error once the receiver has closed.
            for byte in VERIFY {
                if client.write_all(&[*byte]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        let start = Instant::now();
        let error = server.receive(IDLE).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(2));
        drop(server);
        sender.join().unwrap();
    }

    #[test]
    fn idle_limit_is_separate_from_the_request_deadline() {
        let (mut client, mut server) = pair();
        server.request_limit = Duration::from_millis(100);
        let sender = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            client.write_all(INFO).unwrap();
            client
        });
        assert!(server.receive(IDLE).unwrap().is_some());
        server.reply(&Response::empty(Status::Ok)).unwrap();
        let client = sender.join().unwrap();
        let error = server.receive(Duration::from_millis(50)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        drop(client);
    }

    #[test]
    fn a_slow_reader_does_not_extend_the_write_deadline() {
        let (mut client, server) = pair();
        let mut socket = server.into_encrypted().unwrap();
        // Each read frees some space, so no single write ever stalls for long.
        let reader = thread::spawn(move || {
            let mut chunk = [0; 65536];
            while matches!(client.read(&mut chunk), Ok(1..)) {
                thread::sleep(Duration::from_millis(20));
            }
        });
        let start = Instant::now();
        let deadline = start + Duration::from_millis(300);
        let error = write_by(&mut socket, &vec![0; 64 << 20], deadline).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        // Without the 4096-byte cap this took 0.96 s.
        assert!(start.elapsed() < Duration::from_millis(800));
        drop(socket);
        reader.join().unwrap();
    }

    #[test]
    fn eof_is_clean_only_between_requests() {
        let (client, mut server) = pair();
        drop(client);
        assert!(server.receive(IDLE).unwrap().is_none());

        let (mut client, mut server) = pair();
        client.write_all(&VERIFY[..VERIFY.len() - 1]).unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let error = server.receive(IDLE).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        drop(server);
        assert_eq!(rest(client), "");
    }
}
