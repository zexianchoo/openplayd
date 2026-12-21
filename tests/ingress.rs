use openplayd::{Profile, receive};
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

struct Publisher(BufReader<TcpStream>);
impl Publisher {
    fn send(&mut self, bytes: &[u8]) {
        self.0.get_mut().write_all(bytes).unwrap();
    }
    fn request(&mut self, method: &str, headers: &str, body: &str, status: u16) -> String {
        self.send(format!("{method} / RTSP/1.0\r\nCSeq: 0007\r\n{headers}\r\n{body}").as_bytes());
        let mut response = String::new();
        while !response.ends_with("\r\n\r\n") {
            assert_ne!(self.0.read_line(&mut response).unwrap(), 0);
        }
        assert!(
            response.starts_with(&format!("RTSP/1.0 {status} ")),
            "{response}"
        );
        if status != 400 {
            assert!(response.contains("CSeq: 0007\r\n"));
        }
        response
    }
    fn announce(&mut self, sdp: &str, status: u16) {
        self.request(
            "ANNOUNCE",
            &format!(
                "Content-Type: application/sdp\r\nContent-Length: {}\r\n",
                sdp.len()
            ),
            sdp,
            status,
        );
    }
    fn setup(&mut self) -> String {
        self.announce("v=0\r\nm=audio 0 RTP/AVP 10\r\n", 200);
        let reply = self.request(
            "SETUP",
            "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n",
            "",
            200,
        );
        format!(
            "{}\r\n",
            reply.lines().find(|s| s.starts_with("Session: ")).unwrap()
        )
    }
}
fn exchange(publish: impl FnOnce(&mut Publisher)) -> (io::Result<()>, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let socket = listener.accept().unwrap().0;
    let worker = thread::spawn(move || {
        let mut out = Vec::new();
        let status = receive(socket, Profile::L16, &mut out);
        (status, out)
    });
    publish(&mut Publisher(BufReader::new(client)));
    worker.join().unwrap()
}
#[test]
fn repeated_records_deliver_only_their_own_samples() {
    for marker in 0..100u8 {
        let (result, out) = exchange(|sender| {
            let session = sender.setup();
            sender.request("RECORD", &session, "", 200);
            sender.send(&[
                b'$', 0, 0, 16, 128, 10, 0, 1, 0, 0, 0, 1, 1, 2, 3, 4, marker, 1, 2, 3,
            ]);
            sender.request("TEARDOWN", &session, "", 200);
        });
        result.unwrap();
        assert_eq!(out, [marker, 1, 2, 3]);
    }
}
#[test]
fn refusal_before_record_produces_no_media() {
    for case in 0..6 {
        let (result, out) = exchange(|sender| match case {
            0 => {
                sender.request(
                    "ANNOUNCE",
                    "Content-Type: application/sdp\r\nContent-Length: 4097\r\n",
                    "",
                    400,
                );
            }
            1 => sender.announce("m=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n", 415),
            2 => {
                sender.setup();
                sender.request("RECORD", "Session: wrong\r\n", "", 454);
            }
            3 => sender.send(b"$"),
            4 => sender.announce("m=audio 0 RTP/AVP 10\r\na=crypto:unsupported\r\n", 415),
            _ => {
                sender.request("RECORD", "", "", 455);
            }
        });
        assert!(result.is_err());
        assert!(out.is_empty());
    }
}
