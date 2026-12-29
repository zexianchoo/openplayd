//! Generated one-frame L16 publication. Never opens a media device.
use openplayd::{
    Profile,
    receiver::{Cancellation, Capabilities, Error, Ingress, Receiver, SessionOutcome},
};
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::mpsc,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(2);

fn local() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 0).into()
}

#[test]
fn reject_before_open_and_unwind_after_open_failure() {
    let mut first = Receiver::loopback(local()).unwrap().start().unwrap();
    let addr = first.local_addr();
    for count in [0, 1001] {
        assert!(matches!(
            Ingress::new(addr, Profile::L16, count),
            Err(Error::InvalidConfig)
        ));
    }
    assert!(matches!(
        Ingress::new(addr, Profile::H264, 2),
        Err(Error::InvalidConfig)
    ));
    assert!(matches!(
        Ingress::new(addr, Profile::L16, 1)
            .unwrap()
            .start(|_| -> io::Result<io::Sink> { panic!("opened before bind") }),
        Err(Error::PortInUse)
    ));
    let reserved = TcpListener::bind(local()).unwrap();
    let other = reserved.local_addr().unwrap();
    drop(reserved);
    let second = Ingress::new(other, Profile::L16, 1).unwrap();
    assert!(matches!(
        second.start(|_| -> io::Result<io::Sink> {
            assert!(TcpListener::bind(other).is_err());
            Err(io::ErrorKind::BrokenPipe.into())
        }),
        Err(Error::Sink)
    ));
    let _rebound = TcpListener::bind(other).unwrap();
    drop(TcpStream::connect_timeout(&addr, LIMIT).unwrap());
    assert_eq!(
        first.outcomes().recv_timeout(LIMIT).unwrap(),
        SessionOutcome::Closed
    );
    first.shutdown().unwrap();
}

#[test]
fn completion_preserves_sink_failure_and_worker_panic() {
    struct Fault(bool);
    impl Write for Fault {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            assert!(!self.0, "planted sink panic");
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    for (panic, expected) in [(false, Error::Publication), (true, Error::Worker)] {
        let instance = Ingress::new(local(), Profile::L16, 1)
            .unwrap()
            .start(|_| Ok(Fault(panic)))
            .unwrap();
        let addr = instance.local_addr();
        let _client = publish(addr, 9);
        assert_eq!(instance.wait(), Err(expected));
        TcpListener::bind(addr).unwrap();
    }
}

struct Blocked {
    stop: Cancellation,
    entered: mpsc::SyncSender<Vec<u8>>,
    release: Option<mpsc::Receiver<()>>,
}

impl Write for Blocked {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.entered.send(bytes.to_vec()).unwrap();
        assert!(self.stop.wait_timeout(Duration::from_secs(5)));
        assert!(self.stop.wait_timeout(Duration::ZERO));
        if let Some(release) = &self.release {
            release.recv_timeout(LIMIT).unwrap();
        }
        Err(io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn request(peer: &mut BufReader<TcpStream>, method: &str, headers: &str, body: &str) -> String {
    write!(
        peer.get_mut(),
        "{method} / RTSP/1.0\r\nCSeq: 1\r\n{headers}\r\n{body}"
    )
    .unwrap();
    let mut response = String::new();
    while !response.ends_with("\r\n\r\n") {
        assert!(response.len() < 4096 && peer.read_line(&mut response).unwrap() > 0);
    }
    assert!(response.starts_with("RTSP/1.0 200 "));
    response
}

fn publish(addr: SocketAddr, marker: u8) -> BufReader<TcpStream> {
    let socket = TcpStream::connect_timeout(&addr, LIMIT).unwrap();
    socket.set_read_timeout(Some(LIMIT)).unwrap();
    socket.set_write_timeout(Some(LIMIT)).unwrap();
    let mut peer = BufReader::new(socket);
    let sdp = "v=0\r\nm=audio 0 RTP/AVP 10\r\n";
    request(
        &mut peer,
        "ANNOUNCE",
        &format!(
            "Content-Type: application/sdp\r\nContent-Length: {}\r\n",
            sdp.len()
        ),
        sdp,
    );
    let reply = request(
        &mut peer,
        "SETUP",
        "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n",
        "",
    );
    let session = reply
        .lines()
        .find(|line| line.starts_with("Session: "))
        .unwrap();
    request(&mut peer, "RECORD", &format!("{session}\r\n"), "");
    peer.get_mut()
        .write_all(&[
            b'$', 0, 0, 16, 128, 10, 0, 1, 0, 0, 0, 1, 1, 2, 3, 4, marker, 1, 2, 3,
        ])
        .unwrap();
    peer
}

#[test]
fn stop_wakes_a_blocked_sink_and_restarts_without_stale_samples() {
    let mut addr = local();
    for marker in [17, 39] {
        let (entered, samples) = mpsc::sync_channel(1);
        let mut instance = Ingress::new(addr, Profile::L16, 2)
            .unwrap()
            .start(|stop| {
                Ok(Blocked {
                    stop,
                    entered,
                    release: None,
                })
            })
            .unwrap();
        assert_eq!(instance.capabilities(), Capabilities::L16);
        if addr.port() != 0 {
            assert_eq!(instance.local_addr(), addr);
        }
        addr = instance.local_addr();
        let _client = publish(addr, marker);
        assert_eq!(samples.recv_timeout(LIMIT).unwrap(), [marker, 1, 2, 3]);
        let start = Instant::now();
        instance.shutdown().unwrap();
        assert!(start.elapsed() < LIMIT);
        assert_eq!(
            instance.outcomes().try_recv().unwrap(),
            SessionOutcome::Cancelled
        );
        assert_eq!(samples.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}

#[test]
fn timeout_does_not_report_a_join_or_lose_ownership() {
    let (entered, samples) = mpsc::sync_channel(1);
    let (resume, release) = mpsc::sync_channel(1);
    let mut instance = Ingress::new(local(), Profile::L16, 1)
        .unwrap()
        .start(|stop| {
            Ok(Blocked {
                stop,
                entered,
                release: Some(release),
            })
        })
        .unwrap();
    let _client = publish(instance.local_addr(), 12);
    assert_eq!(samples.recv_timeout(LIMIT).unwrap(), [12, 1, 2, 3]);
    assert_eq!(
        instance.shutdown_timeout(Duration::ZERO),
        Err(Error::ShutdownTimeout)
    );
    assert!(!instance.is_finished());
    resume.send(()).unwrap();
    instance.shutdown().unwrap();
    assert!(instance.is_finished());
    assert_eq!(samples.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}
