//! T7 preflight only. No receiver sessions, playback, discovery or devices.
mod sync;

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const STOP_LIMIT: Duration = Duration::from_secs(2);

fn probe(
    listener: &TcpListener,
    cycle: u32,
    serve: fn(TcpStream) -> io::Result<()>,
) -> io::Result<Duration> {
    let mut client = TcpStream::connect_timeout(&listener.local_addr()?, STOP_LIMIT)?;
    client.set_read_timeout(Some(STOP_LIMIT))?;
    client.set_write_timeout(Some(STOP_LIMIT))?;
    let (stream, peer) = listener.accept()?;
    assert_eq!(peer, client.local_addr()?);

    // Bound the wait even if a worker drops the socket but hangs during cleanup.
    let (done, completion) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let result = serve(stream);
        let _ = done.send(());
        result
    });

    // Even on a protocol mismatch, signal EOF and check the worker's result.
    let exchanges =
        options(&mut client, cycle * 2 - 1).and_then(|_| options(&mut client, cycle * 2));
    let start = Instant::now();
    let shutdown = client.shutdown(Shutdown::Write);
    // Keep the original read timeout. The socket may already be closed on macOS.
    let eof = client.read(&mut [0]);
    let remaining = STOP_LIMIT.saturating_sub(start.elapsed());
    if completion.recv_timeout(remaining) == Err(mpsc::RecvTimeoutError::Timeout) {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "worker did not stop",
        ));
    }
    worker
        .join()
        .map_err(|_| io::Error::other("worker panicked"))??;
    exchanges?;
    shutdown?;
    if eof? != 0 {
        return Err(io::Error::other("expected EOF after final reply"));
    }
    let elapsed = start.elapsed();
    if elapsed > STOP_LIMIT {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "late teardown"));
    }
    Ok(elapsed)
}

fn options(client: &mut TcpStream, seq: u32) -> io::Result<()> {
    let request = format!("OPTIONS * RTSP/1.0\r\nCSeq: {seq}\r\n\r\n");
    client.write_all(request.as_bytes())?;
    let expected =
        format!("RTSP/1.0 200 OK\r\nCSeq: {seq}\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n");
    let mut reply = vec![0; expected.len()];
    client.read_exact(&mut reply)?;
    if reply != expected.as_bytes() {
        return Err(io::Error::other(format!(
            "unexpected response to CSeq {seq}"
        )));
    }
    Ok(())
}

// Sample the test process, not the standalone daemon. Missing ps is not zero RSS.
fn rss_kib() -> Option<u64> {
    if !cfg!(unix) {
        return None;
    }
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[test]
fn loopback_100_connections() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut slowest = Duration::ZERO;
    for cycle in 1..=100 {
        let elapsed = probe(&listener, cycle, openplayd::serve)
            .unwrap_or_else(|error| panic!("cycle {cycle}: {error}"));
        slowest = slowest.max(elapsed);
        if cycle % 10 == 0 {
            let rss = rss_kib().map_or_else(|| "unavailable".into(), |n| n.to_string());
            eprintln!("cycle={cycle} test_process_rss_kib={rss}");
        }
    }
    eprintln!("loopback only: 100 connections, max EOF and join time={slowest:?}");
    Ok(())
}

#[test]
fn unexpected_disconnect_fails_the_cycle() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    assert!(probe(&listener, 1, |_| Ok(())).is_err());
    Ok(())
}

#[test]
fn cleanup_failure_after_successful_reply_is_not_ignored() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let result = probe(&listener, 1, |stream| {
        openplayd::serve(stream)?;
        Err(io::Error::other("injected stop failure"))
    });
    assert_eq!(result.unwrap_err().to_string(), "injected stop failure");
    Ok(())
}
