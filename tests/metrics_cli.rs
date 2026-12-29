//! Probe the shipped binary, not a mock HTTP endpoint.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(5);
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn launch(args: &[&str]) -> (Process, mpsc::Receiver<String>) {
    let mut child = Process(
        Command::new(env!("CARGO_BIN_EXE_openplayd"))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stderr = child.0.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    (child, rx)
}

fn wait(child: &mut Process) -> bool {
    let until = Instant::now() + WAIT;
    loop {
        if let Some(exit) = child.0.try_wait().unwrap() {
            return exit.success();
        }
        assert!(Instant::now() < until, "receiver did not exit");
        thread::sleep(Duration::from_millis(10));
    }
}

fn endpoint(lines: &mpsc::Receiver<String>, prefix: &str) -> SocketAddr {
    let line = lines.recv_timeout(WAIT).unwrap();
    let addr: SocketAddr = line
        .strip_prefix(prefix)
        .expect("missing startup diagnostic")
        .parse()
        .unwrap();
    assert!(addr.ip().is_loopback() && addr.port() != 0);
    addr
}

fn scrape(addr: SocketAddr) -> String {
    let mut s = TcpStream::connect_timeout(&addr, WAIT).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    s.write_all(b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut reply = String::new();
    s.take(32768).read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"));
    reply.split_once("\r\n\r\n").unwrap().1.to_owned()
}

#[test]
fn metrics_follow_rtsp_and_stop_with_the_process() {
    let (mut child, lines) = launch(&["--metrics", "127.0.0.1:0", "--port", "0"]);
    let rtsp = endpoint(&lines, "openplayd: RTSP on ");
    let http = endpoint(&lines, "openplayd: metrics on ");
    assert!(scrape(http).contains("\nopenplayd_connections_total 0\n"));
    let mut client = TcpStream::connect_timeout(&rtsp, WAIT).unwrap();
    client.set_read_timeout(Some(WAIT)).unwrap();
    client
        .write_all(b"OPTIONS * RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: private-test\r\n\r\n")
        .unwrap();
    let mut line = String::new();
    BufReader::new(&client).read_line(&mut line).unwrap();
    assert!(line.starts_with("RTSP/1.0 200"));
    let text = scrape(http);
    assert!(text.contains("\nopenplayd_connections_total 1\n"));
    assert!(text.contains("\nopenplayd_active_connections 1\n"));
    assert!(!text.contains("private-test"));
    drop(client);
    #[cfg(unix)]
    {
        assert!(
            Command::new("kill")
                .args(["-INT", &child.0.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        assert!(wait(&mut child));
    }
    #[cfg(not(unix))]
    {
        child.0.kill().unwrap();
        let _ = wait(&mut child);
    }
    TcpListener::bind(rtsp).unwrap();
    TcpListener::bind(http).unwrap();
}

#[test]
fn rtsp_bind_failure_releases_metrics_without_announcing_readiness() {
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port().to_string();
    let http = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (mut child, lines) = launch(&["--metrics", &http.to_string(), "--port", &port]);
    assert!(!wait(&mut child));
    let diagnostic = lines.iter().collect::<String>();
    assert!(diagnostic.contains("port in use"));
    assert!(!diagnostic.contains("metrics on") && !diagnostic.contains("RTSP on"));
    TcpListener::bind(http).unwrap();
}

#[test]
fn metrics_are_opt_in_and_invalid_invocations_do_not_start_rtsp() {
    let (_probe, lines) = launch(&["--port", "0"]);
    endpoint(&lines, "openplayd: RTSP on ");
    assert!(matches!(
        lines.recv_timeout(Duration::from_millis(100)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = busy.local_addr().unwrap().to_string();
    for args in [
        vec!["--metrics"],
        vec!["--metrics", "private-test"],
        vec!["--metrics", "0.0.0.0:0"],
        vec!["--metrics", "[::]:0"],
        vec!["--metrics", "127.0.0.1:0", "--help"],
        vec!["--metrics", "127.0.0.1:0", "--metrics", "127.0.0.1:0"],
        vec!["--metrics", &addr, "--port", "0"],
        vec!["--port", "0", "--metrics", "127.0.0.1:0"],
    ] {
        let (mut child, lines) = launch(&args);
        assert!(!wait(&mut child));
        let msg = lines.iter().collect::<String>();
        assert!(
            !msg.is_empty()
                && !msg.contains("private-test")
                && !msg.contains("RTSP on ")
                && !msg.contains("metrics on ")
        );
    }
}
