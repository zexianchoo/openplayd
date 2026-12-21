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
    fn sample(&mut self, seq: u8) {
        self.send(&[
            b'$', 0, 0, 16, 128, 10, 0, seq, 0, 0, 0, seq, 1, 2, 3, 4, seq, 1, 2, 3,
        ]);
    }
    fn setup(&mut self) -> String {
        self.setup_track("v=0\r\nm=audio 0 RTP/AVP 10\r\n")
    }
    fn setup_track(&mut self, sdp: &str) -> String {
        self.announce(sdp, 200);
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
    exchange_with(Profile::L16, Vec::new(), publish)
}
fn exchange_with<W: Write + Send + 'static>(
    profile: Profile,
    mut out: W,
    publish: impl FnOnce(&mut Publisher),
) -> (io::Result<()>, W) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let socket = listener.accept().unwrap().0;
    let worker = thread::spawn(move || {
        let status = receive(socket, profile, &mut out);
        (status, out)
    });
    publish(&mut Publisher(BufReader::new(client)));
    worker.join().unwrap()
}
#[test]
fn invalid_session_counts_fail_before_binding() {
    for (kind, count) in [("l16", "0"), ("l16", "1001"), ("l16", "-2"), ("h264", "2")] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_openplayd"))
            .args(["--receive", kind, "0", "--sessions", count])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("RTSP on"));
    }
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
fn control_reset_discards_pending_and_resumes_with_a_fresh_timeline() {
    let (result, out) = exchange(|sender| {
        let session = sender.setup();
        sender.request("RECORD", &session, "", 200);
        sender.sample(5);
        sender.sample(7);
        for _ in 0..20 {
            sender.request("PAUSE", &session, "", 200);
            sender.request("FLUSH", &session, "", 200);
            sender.request("RECORD", &session, "", 200);
        }
        sender.sample(1);
        sender.request("TEARDOWN", &session, "", 200);
    });
    result.unwrap();
    assert_eq!(out, [5, 1, 2, 3, 1, 1, 2, 3]);
}

#[test]
fn both_endings_drain_valid_samples_past_a_gap() {
    for teardown in [true, false] {
        let (result, out) = exchange(|sender| {
            let session = sender.setup();
            sender.request("RECORD", &session, "", 200);
            sender.sample(1);
            sender.sample(3);
            if teardown {
                sender.request("TEARDOWN", &session, "", 200);
            }
        });
        result.unwrap();
        assert_eq!(out, [1, 1, 2, 3, 3, 1, 2, 3]);
    }
}

#[test]
fn idle_publisher_releases_late_audio_and_detects_sink_errors() {
    use std::sync::mpsc;
    struct Samples(mpsc::Sender<u8>, bool);
    impl Write for Samples {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.send(buf[0]).unwrap();
            if self.1 && buf[0] == 3 {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for fail in [false, true] {
        let (tx, rx) = mpsc::channel();
        let (result, _) = exchange_with(Profile::L16, Samples(tx, fail), |sender| {
            let session = sender.setup();
            sender.request("RECORD", &session, "", 200);
            sender.sample(1);
            sender.sample(3);
            // No following packet, control request or EOF to prompt the queue.
            for n in [1, 3] {
                assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), n);
            }
        });
        if fail {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn unfinished_fragment_is_not_a_successful_capture() {
    for teardown in [true, false] {
        let (result, out) = exchange_with(Profile::H264, Vec::new(), |sender| {
            let session =
                sender.setup_track("v=0\r\nm=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n");
            sender.request("RECORD", &session, "", 200);
            sender.send(&[
                b'$', 0, 0, 15, 128, 96, 0, 1, 0, 0, 0, 1, 1, 2, 3, 4, 0x7c, 0x85, 1,
            ]);
            if teardown {
                sender.request("TEARDOWN", &session, "", 400);
            }
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(out.is_empty());
    }
}

#[test]
fn reject_conflicting_transport_parameters() {
    for extra in [";multicast", ";interleaved=2-3", ";mode=play", ";unicast"] {
        let (result, out) = exchange(|sender| {
            sender.announce("v=0\r\nm=audio 0 RTP/AVP 10\r\n", 200);
            sender.request(
                "SETUP",
                &format!("Transport: RTP/AVP/TCP;unicast;interleaved=0-1{extra}\r\n"),
                "",
                461,
            );
        });
        assert!(result.is_err() && out.is_empty());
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
