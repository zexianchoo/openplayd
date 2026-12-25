//! Run the actual executable, never a valid LAN invocation.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);
struct Probe(Child);

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Probe {
    fn start(args: &[&str]) -> (Self, String) {
        let mut child = Self(
            Command::new(env!("CARGO_BIN_EXE_openplayd"))
                .args(args)
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let stderr = child.0.stderr.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            BufReader::new(stderr).read_line(&mut line).unwrap();
            let _ = tx.send(line);
        });
        (child, rx.recv_timeout(TIMEOUT).unwrap())
    }

    fn exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "daemon did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    fn interrupt(mut self) {
        assert!(
            Command::new("kill")
                .args(["-INT", &self.0.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        assert!(self.exit().success());
    }
}

#[cfg(unix)]
#[test]
fn idle_interrupt_releases_the_listener() {
    let (child, line) = Probe::start(&["--port", "0"]);
    let addr: SocketAddr = line
        .trim_end()
        .strip_prefix("openplayd: RTSP on ")
        .unwrap()
        .parse()
        .unwrap();
    assert!(addr.ip().is_loopback());
    child.interrupt();
    std::net::TcpListener::bind(addr).unwrap();
}

#[test]
fn rejects_incomplete_and_unsafe_options_without_revealing_input() {
    for args in [
        &["--advertise"][..],
        &["--bind", "synthetic-marker"],
        &["--advertise", "--bind", "127.0.0.1:0"],
        &["--bind", "0.0.0.0:0", "--advertise"],
        &["--advertise", "--bind", "[::1]:0"],
    ] {
        let (mut child, line) = Probe::start(args);
        assert_eq!(child.exit().code(), Some(1));
        if cfg!(feature = "discovery") && args.len() == 3 {
            assert_eq!(line, "openplayd: cannot start advertised listener\n");
        } else {
            assert_eq!(line, "openplayd: usage: openplayd [--port PORT]\n");
        }
    }
}

#[test]
fn native_mode_without_a_usable_provider_exits_before_listening() {
    for args in [
        &["--native"][..],
        &["--native", "--bind", "synthetic-marker"],
        &["--native", "--bind", "127.0.0.1:0"],
        &["--mirror"],
        &["--mirror", "--bind", "synthetic-marker"],
        &["--mirror", "--bind", "127.0.0.1:0"],
    ] {
        let (mut child, line) = Probe::start(args);
        assert_eq!(child.exit().code(), Some(1));
        assert!(line.starts_with("openplayd: "));
        for leak in ["RTSP on", "synthetic-marker", "127.0.0.1"] {
            assert!(!line.contains(leak));
        }
    }
}

fn connect(addr: SocketAddr) -> TcpStream {
    let socket = TcpStream::connect_timeout(&addr, TIMEOUT).unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket.set_write_timeout(Some(TIMEOUT)).unwrap();
    socket
}

#[test]
fn loopback_admits_32_probes_and_stops_with_active_clients() {
    let (child, line) = Probe::start(&["--port", "0"]);
    let addr: SocketAddr = line
        .trim_end()
        .strip_prefix("openplayd: RTSP on ")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(addr.ip(), std::net::Ipv4Addr::LOCALHOST);
    assert_ne!(addr.port(), 0);
    let expected = b"RTSP/1.0 200 OK\r\nCSeq: 03\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n";
    let mut clients = Vec::new();
    for _ in 0..32 {
        let mut client = connect(addr);
        client
            .write_all(b"OPTIONS * RTSP/1.0\r\nCSeq: 03\r\n\r\n")
            .unwrap();
        let mut reply = vec![0; expected.len()];
        client.read_exact(&mut reply).unwrap();
        assert_eq!(reply, expected);
        clients.push(client);
    }
    let mut extra = connect(addr);
    match extra.read(&mut [0]) {
        Ok(0) => (),
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
        result => panic!("33rd connection not rejected: {result:?}"),
    }
    #[cfg(unix)]
    child.interrupt();
    #[cfg(not(unix))]
    drop(child);
}
