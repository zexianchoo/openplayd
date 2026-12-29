//! Opt-in, single-request HTTP transport for local Prometheus scrapes.

use super::Metrics;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(not(unix))]
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CLIENTS: usize = 8;
const HEADER_LIMIT: usize = 4096;
const READ_LIMIT: Duration = Duration::from_millis(750);
const WRITE_LIMIT: Duration = Duration::from_millis(750);

/// Owns the listener and its worker. Dropping this guard stops both, including pending I/O.
pub struct Exporter {
    addr: SocketAddr,
    #[cfg(unix)]
    stop: Option<UnixStream>,
    #[cfg(not(unix))]
    stop: Option<mpsc::SyncSender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Exporter {
    /// Bind only `127.0.0.1` or `::1`. Port zero requests an ephemeral port.
    pub fn bind(addr: SocketAddr, metrics: Metrics) -> io::Result<Self> {
        if !matches!(
            addr.ip(),
            IpAddr::V4(Ipv4Addr::LOCALHOST) | IpAddr::V6(Ipv6Addr::LOCALHOST)
        ) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected localhost",
            ));
        }
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        #[cfg(unix)]
        let (stop, shutdown) = UnixStream::pair()?;
        #[cfg(not(unix))]
        let (stop, shutdown) = mpsc::sync_channel(1);
        let worker = thread::Builder::new().spawn(move || {
            let mut clients = Vec::with_capacity(CLIENTS);
            // Bound accepts as well as active sockets so a flood cannot starve I/O or shutdown.
            while wait_for_work(&listener, &clients, &shutdown) {
                for _ in 0..CLIENTS {
                    let Ok((socket, peer)) = listener.accept() else {
                        break;
                    };
                    if clients.len() < CLIENTS
                        && peer.ip().is_loopback()
                        && socket.set_nonblocking(true).is_ok()
                    {
                        clients.push(Client::new(socket));
                    }
                }
                clients.retain_mut(|client| match client.advance(&metrics) {
                    Ok(keep) => keep,
                    Err(e) => matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ),
                });
            }
        })?;
        Ok(Self {
            addr,
            stop: Some(stop),
            worker: Some(worker),
        })
    }

    /// The bound address, including the assigned port.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Exporter {
    fn drop(&mut self) {
        // Disconnect before joining. The worker observes EOF without any wake traffic.
        drop(self.stop.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// A partial client must not delay another scrape. Wait for shutdown, the
// listener or any client's next operation, timing out only for expiry.
#[cfg(unix)]
fn wait_for_work(listener: &TcpListener, clients: &[Client], stop: &UnixStream) -> bool {
    use nix::poll::{PollFd, PollFlags, poll};
    use std::os::fd::AsFd;
    let mut fds: [_; CLIENTS + 2] =
        std::array::from_fn(|_| PollFd::new(listener.as_fd(), PollFlags::POLLIN));
    fds[0] = PollFd::new(stop.as_fd(), PollFlags::POLLIN);
    for (slot, client) in fds[2..].iter_mut().zip(clients) {
        let events = match client.transfer {
            Transfer::Read(_) => PollFlags::POLLIN,
            Transfer::Write(_) => PollFlags::POLLOUT,
        };
        *slot = PollFd::new(client.socket.as_fd(), events);
    }
    let deadline = clients.iter().map(|client| client.deadline).min();
    loop {
        let timeout = deadline.map_or(nix::poll::PollTimeout::NONE, |end| {
            // Round up so a sub-millisecond remainder cannot cause a busy loop.
            let ms = end
                .saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(1_000_000);
            u16::try_from(ms).unwrap_or(u16::MAX).into()
        });
        match poll(&mut fds[..clients.len() + 2], timeout) {
            Ok(_) => return fds[0].revents() == Some(PollFlags::empty()),
            Err(nix::errno::Errno::EINTR) => continue,
            Err(_) => return false,
        }
    }
}

#[cfg(not(unix))]
fn wait_for_work(_: &TcpListener, _: &[Client], stop: &mpsc::Receiver<()>) -> bool {
    stop.recv_timeout(Duration::from_millis(10)) == Err(mpsc::RecvTimeoutError::Timeout)
}

enum Transfer {
    // Include a byte of lookahead for extra data following a maximum-size header.
    Read(Box<[u8; HEADER_LIMIT + 1]>),
    Write(String),
}

struct Client {
    socket: TcpStream,
    transfer: Transfer,
    offset: usize,
    deadline: Instant,
}

impl Client {
    fn new(socket: TcpStream) -> Self {
        Self {
            socket,
            transfer: Transfer::Read(Box::new([0; HEADER_LIMIT + 1])),
            offset: 0,
            deadline: Instant::now() + READ_LIMIT,
        }
    }

    // One nonblocking operation per turn. Partial progress never extends a deadline.
    fn advance(&mut self, metrics: &Metrics) -> io::Result<bool> {
        if Instant::now() >= self.deadline {
            return Ok(false);
        }
        match &mut self.transfer {
            Transfer::Read(bytes) => {
                let count = self.socket.read(&mut bytes[self.offset..])?;
                if count == 0 {
                    return Ok(false);
                }
                let start = self.offset.saturating_sub(3);
                self.offset += count;
                let head = &bytes[..self.offset];
                if head.len() < HEADER_LIMIT && !head[start..].windows(4).any(|w| w == b"\r\n\r\n")
                {
                    return Ok(true);
                }
                self.transfer = Transfer::Write(response(head, metrics));
                self.offset = 0;
                self.deadline = Instant::now() + WRITE_LIMIT;
                Ok(true)
            }
            Transfer::Write(reply) => {
                let count = self.socket.write(&reply.as_bytes()[self.offset..])?;
                self.offset += count;
                Ok(count != 0 && self.offset < reply.len())
            }
        }
    }
}

fn response(head: &[u8], metrics: &Metrics) -> String {
    if !valid_scrape(head) {
        return "HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".into();
    }
    let body = metrics.prometheus();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; version=0.0.4; charset=utf-8\r\n\
             Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn valid_scrape(bytes: &[u8]) -> bool {
    if bytes.len() > HEADER_LIMIT {
        return false;
    }
    let Some(head) = bytes.strip_suffix(b"\r\n\r\n") else {
        return false;
    };
    let Ok(head) = std::str::from_utf8(head) else {
        return false;
    };
    let mut lines = head.split("\r\n");
    let needs_host = match lines.next() {
        Some("GET /metrics HTTP/1.1") => true,
        Some("GET /metrics HTTP/1.0") => false,
        _ => return false,
    };
    let mut host = false;
    let mut length = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            || !value.bytes().all(|b| matches!(b, b'\t' | b' '..=b'~'))
        {
            return false;
        }
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("host") {
            if host || !valid_host(value) {
                return false;
            }
            host = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            if length || value != "0" {
                return false;
            }
            length = true;
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("expect")
        {
            return false;
        }
    }
    host || !needs_host
}

// Check the authority syntax without resolving or retaining a client-supplied host.
fn valid_host(value: &str) -> bool {
    let (host, port) = if value.ends_with(']') {
        (value, None)
    } else if let Some((host, port)) = value.rsplit_once(':') {
        (host, Some(port))
    } else {
        (value, None)
    };
    if port.is_some_and(|p| !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().is_err()) {
        return false;
    }
    if let Some(ip) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return ip.parse::<Ipv6Addr>().is_ok();
    }
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::{Exporter, Metrics, valid_scrape};
    use std::io::{self, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::{Duration, Instant};

    const GET: &str = "GET /metrics HTTP/1.1\r\nHost: localhost\r\n\r\n";

    fn start() -> Exporter {
        Exporter::bind(([127, 0, 0, 1], 0).into(), Metrics::default()).unwrap()
    }

    fn connect(addr: SocketAddr) -> TcpStream {
        let timeout = Duration::from_secs(2);
        let socket = TcpStream::connect_timeout(&addr, timeout).unwrap();
        socket.set_read_timeout(Some(timeout)).unwrap();
        socket.set_write_timeout(Some(timeout)).unwrap();
        socket
    }

    fn request(addr: SocketAddr, request: &str) -> String {
        let mut socket = connect(addr);
        socket.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap(); // Server must close without a client FIN.
        response
    }

    #[test]
    fn only_exact_localhost_addresses_are_bindable() {
        for addr in [
            "0.0.0.0:0",
            "127.0.0.2:0",
            "192.0.2.1:0",
            "[::]:0",
            "[::ffff:127.0.0.1]:0",
        ] {
            let result = Exporter::bind(addr.parse().unwrap(), Metrics::default());
            assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::InvalidInput));
        }
        for addr in ["127.0.0.1:0", "[::1]:0"] {
            let addr: SocketAddr = addr.parse().unwrap();
            let metrics = Metrics::default();
            let exporter = Exporter::bind(addr, metrics.clone()).unwrap();
            let bound = exporter.local_addr();
            assert_eq!(bound.ip(), addr.ip());
            assert_ne!(bound.port(), 0);
            let response = request(bound, GET);
            let (head, body) = response.split_once("\r\n\r\n").unwrap();
            assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
            assert!(
                head.lines()
                    .any(|line| line == "Content-Type: text/plain; version=0.0.4; charset=utf-8")
            );
            assert!(head.lines().any(|line| line == "Connection: close"));
            assert!(
                head.lines()
                    .any(|line| line == format!("Content-Length: {}", body.len()))
            );
            assert_eq!(body, metrics.prometheus());
        }
    }

    #[test]
    fn rejects_other_routes_bad_framing_and_bodies_without_reflection() {
        let exporter = start();
        let addr = exporter.local_addr();
        for line in [
            "POST /metrics HTTP/1.1",
            "HEAD /metrics HTTP/1.1",
            "GET / HTTP/1.1",
            "GET /metrics?private HTTP/1.1",
            "GET /metrics/ HTTP/1.1",
            "GET /metrics HTTP/2",
            "GET  /metrics HTTP/1.1",
        ] {
            let response = request(addr, &format!("{line}\r\nHost: localhost\r\n\r\n"));
            assert!(response.starts_with("HTTP/1.1 4"));
            assert!(!response.contains("private"));
        }
        for headers in [
            "Host: ",
            "Host: one\r\nHOST: two",
            "Host: bad host",
            "Missing-Colon",
            "Host: localhost\r\nBad Name: value",
            "Host: localhost\r\nX: a\0b",
            "Host: localhost\nX: bad",
            "Host: localhost\r\n Content-Length: 1",
            "Host: localhost\r\nContent-Length : 1",
            "Host: localhost\r\ncontent-length: 1",
            "Host: localhost\r\nContent-Length: -1",
            "Host: localhost\r\nContent-Length: 0\r\nContent-Length: 0",
            "Host: localhost\r\nTransfer-Encoding: chunked",
        ] {
            let response = request(addr, &format!("GET /metrics HTTP/1.1\r\n{headers}\r\n\r\n"));
            assert!(response.starts_with("HTTP/1.1 4"));
        }
        assert!(
            request(
                addr,
                "GET /metrics HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\nbody"
            )
            .starts_with("HTTP/1.1 4")
        );
        assert!(request(addr, GET).starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn parser_requires_exactly_one_bounded_bodyless_request() {
        assert!(valid_scrape(
            b"GET /metrics HTTP/1.1\r\nHost: [::1]:9000\r\nAccept: */*\r\n\r\n"
        ));
        assert!(!valid_scrape(b"GET /metrics HTTP/1.1\r\n\r\n"));
        assert!(!valid_scrape(
            b"GET /metrics HTTP/1.1\r\nHost: localhost:99999\r\n\r\n"
        ));
        assert!(!valid_scrape(b"GET /metrics HTTP/1.0\r\nX: \xff\r\n\r\n"));
        assert!(!valid_scrape(format!("{GET}body").as_bytes()));
        assert!(!valid_scrape(format!("{GET}{GET}").as_bytes()));
        let oversize = format!("GET /metrics HTTP/1.0\r\nX: {}\r\n\r\n", "x".repeat(4096));
        assert!(!valid_scrape(oversize.as_bytes()));
    }

    #[test]
    fn accepts_split_headers_at_limit_but_not_unterminated_input_at_limit() {
        let exporter = start();
        let addr = exporter.local_addr();
        let head = "GET /metrics HTTP/1.0\r\nContent-Length: 0\r\nX-Padding: ";
        let padded = format!("{head}{}", "a".repeat(4096 - head.len()));
        let mut socket = connect(addr);
        socket.write_all(&padded.as_bytes()[..4092]).unwrap();
        socket.write_all(b"\r\n\r").unwrap();
        socket.write_all(b"\n").unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(request(addr, &padded).starts_with("HTTP/1.1 4"));
    }

    #[test]
    fn trickle_does_not_block_a_scrape_or_renew_the_deadline() {
        let exporter = start();
        let addr = exporter.local_addr();
        let mut slow = connect(addr);
        slow.write_all(b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nX: ")
            .unwrap();
        let start = Instant::now();
        assert!(request(addr, GET).starts_with("HTTP/1.1 200"));
        slow.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let mut ticks = 0;
        loop {
            assert!(start.elapsed() < Duration::from_secs(2));
            match slow.read(&mut [0]) {
                Ok(0) => break,
                // A byte in flight when the server closes can cause a reset instead of EOF.
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    slow.write_all(b"x").unwrap();
                    ticks += 1;
                }
                _ => panic!("expected silence followed by closure"),
            }
        }
        assert!(ticks > 0);
    }

    #[cfg(unix)]
    #[test]
    fn idle_wait_blocks_until_shutdown() {
        use std::sync::mpsc;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (stop, shutdown) = super::UnixStream::pair().unwrap();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            tx.send(super::wait_for_work(&listener, &[], &shutdown))
                .unwrap();
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        drop(stop);
        assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
        worker.join().unwrap();
    }

    #[test]
    fn silent_client_expires_without_other_socket_activity() {
        let exporter = start();
        let start = Instant::now();
        let mut silent = connect(exporter.local_addr());
        assert_eq!(silent.read(&mut [0]).unwrap(), 0);
        assert!(start.elapsed() >= super::READ_LIMIT);
        assert!(request(exporter.local_addr(), GET).starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn full_capacity_sheds_load_and_drop_closes_pending_connections() {
        let exporter = start();
        let addr = exporter.local_addr();
        let mut pending: Vec<_> = (0..8).map(|_| connect(addr)).collect();
        let start = Instant::now();
        assert_eq!(connect(addr).read(&mut [0]).unwrap(), 0);
        assert!(start.elapsed() < Duration::from_millis(500));
        let start = Instant::now();
        drop(exporter);
        assert!(start.elapsed() < Duration::from_millis(500));
        for socket in &mut pending {
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        }
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_err());
    }
}
