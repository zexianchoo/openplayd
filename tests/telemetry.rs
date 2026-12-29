//! Public, synthetic loopback checks. No exporter, multicast, device or credential.
use openplayd::{
    receiver::{MAX_CONNECTIONS, Receiver, Running, SessionOutcome},
    telemetry::Metrics,
};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::TcpStream,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(5);

fn receiver() -> Receiver {
    Receiver::loopback(([127, 0, 0, 1], 0).into()).unwrap()
}

fn probe(server: &Running) -> TcpStream {
    let mut stream = TcpStream::connect(server.local_addr()).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream
        .write_all(b"OPTIONS * RTSP/1.0\r\nCSeq: 948623\r\nUser-Agent: private-test\r\n\r\n")
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("RTSP/1.0 200"));
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
    }
    stream
}

#[test]
fn live_counts_are_private_to_the_handle_and_survive_shutdown() {
    let a = Metrics::default();
    let b = Metrics::default();
    let mut first = receiver().with_metrics(a.clone()).start().unwrap();
    let mut second = receiver().with_metrics(b.clone()).start().unwrap();
    let one = probe(&first);
    let _two = probe(&first);
    let _other = probe(&second);
    assert_eq!(a.snapshot().connections_total, 2);
    assert_eq!(a.snapshot().active_connections, 2);
    assert_eq!(b.snapshot().connections_total, 1);
    let text = a.prometheus();
    assert!(text.contains("\nopenplayd_active_connections 2\n"));
    for private in ["127.0.0.1", "948623", "private-test"] {
        assert!(!text.contains(private));
    }
    drop(one);
    assert_eq!(
        first.outcomes().recv_timeout(WAIT).unwrap(),
        SessionOutcome::Closed
    );
    assert_eq!(a.snapshot().active_connections, 1);
    first.shutdown().unwrap();
    assert_eq!(a.snapshot().active_connections, 0);
    assert_eq!(a.snapshot().connections_total, 2);
    assert_eq!(b.snapshot().active_connections, 1);
    second.shutdown().unwrap();
    assert_eq!(b.snapshot().active_connections, 0);
}

#[test]
fn shutdown_joins_idle_and_mid_header_peers_before_returning() {
    let metrics = Metrics::default();
    let mut server = receiver().with_metrics(metrics.clone()).start().unwrap();
    let mut idle = probe(&server);
    let mut partial = probe(&server);
    partial.write_all(b"OPT").unwrap();
    assert_eq!(metrics.snapshot().active_connections, 2);

    // Neither client cooperates with shutdown by closing its write side.
    server.shutdown().unwrap();
    assert!(server.is_finished());
    assert_eq!(metrics.snapshot().active_connections, 0);
    assert_eq!(metrics.snapshot().connections_total, 2);
    for peer in [&mut idle, &mut partial] {
        assert_eq!(
            server.outcomes().try_recv().unwrap(),
            SessionOutcome::Cancelled
        );
        match peer.read(&mut [0]) {
            Ok(0) => (),
            Err(e) if e.kind() == ErrorKind::ConnectionReset => (),
            other => panic!("expected connection closure, got {other:?}"),
        }
    }
    assert_eq!(
        server.outcomes().try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
}

#[test]
fn capacity_rejection_does_not_start_a_worker() {
    let metrics = Metrics::default();
    let mut server = receiver().with_metrics(metrics.clone()).start().unwrap();
    let _held: Vec<_> = (0..MAX_CONNECTIONS).map(|_| probe(&server)).collect();
    let _extra = TcpStream::connect(server.local_addr()).unwrap();
    assert_eq!(
        server.outcomes().recv_timeout(WAIT).unwrap(),
        SessionOutcome::Refused
    );
    let snapshot = metrics.snapshot();
    assert_eq!(snapshot.active_connections, MAX_CONNECTIONS as u64);
    assert_eq!(snapshot.connections_total, MAX_CONNECTIONS as u64);
    assert_eq!(snapshot.rejections_total, 1);
    server.shutdown().unwrap();
    assert_eq!(metrics.snapshot().active_connections, 0);
}

#[test]
fn prometheus_has_only_fixed_families_and_labels_including_zero_series() {
    let text = Metrics::default().prometheus();
    assert!(text.ends_with('\n'));
    let mut lines = text.lines();
    let routes = [
        "{route=\"mirror\"}",
        "{route=\"direct\"}",
        "{route=\"music\"}",
    ];
    let outcomes = ["{outcome=\"success\"}", "{outcome=\"failure\"}"];
    let plain = [""];
    for (name, kind, labels) in [
        ("connections_total", "counter", plain.as_slice()),
        ("active_connections", "gauge", &plain),
        ("rejections_total", "counter", &plain),
        ("pairing_total", "counter", &outcomes),
        ("active_media_sessions", "gauge", &routes),
        ("media_starts_total", "counter", &routes),
        ("media_ends_total", "counter", &routes),
        ("video_frames_submitted_total", "counter", &plain),
        ("video_frames_dropped_total", "counter", &plain),
        ("audio_output_samples_total", "counter", &plain),
        ("uptime_seconds", "gauge", &plain),
    ] {
        let name = format!("openplayd_{name}");
        assert!(
            lines
                .next()
                .unwrap()
                .strip_prefix(&format!("# HELP {name} "))
                .is_some_and(|help| !help.is_empty())
        );
        assert_eq!(lines.next().unwrap(), format!("# TYPE {name} {kind}"));
        for label in labels {
            let (key, value) = lines.next().unwrap().split_once(' ').unwrap();
            assert_eq!(key, format!("{name}{label}"));
            let value = value.parse::<u64>().unwrap();
            if name != "openplayd_uptime_seconds" {
                assert_eq!(value, 0);
            }
        }
    }
    assert_eq!(lines.next(), None);
}

#[cfg(all(feature = "discovery", feature = "pairing"))]
#[test]
fn native_probes_are_not_pairing_attempts_and_an_invalid_attempt_counts_once() {
    for native_first in [false, true] {
        let metrics = Metrics::default();
        let native = openplayd::native::Receiver::new(|_| panic!("unexpected challenge"));
        let builder = if native_first {
            receiver().with_native(native).with_metrics(metrics.clone())
        } else {
            receiver().with_metrics(metrics.clone()).with_native(native)
        };
        let mut server = builder.start().unwrap();
        drop(probe(&server));
        assert_eq!(
            server.outcomes().recv_timeout(WAIT).unwrap(),
            SessionOutcome::Closed
        );
        assert_eq!(metrics.snapshot().pairing_failure_total, 0);
        let mut invalid = TcpStream::connect(server.local_addr()).unwrap();
        invalid
            .write_all(
                b"POST /pair-verify RTSP/1.0\r\nCSeq: 1\r\n\
              Content-Type: application/octet-stream\r\nContent-Length: 1\r\n\r\n!",
            )
            .unwrap();
        assert_eq!(
            server.outcomes().recv_timeout(WAIT).unwrap(),
            SessionOutcome::Failed
        );
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.pairing_failure_total, 1);
        assert_eq!(snapshot.pairing_success_total, 0);
        assert_eq!(snapshot.active_connections, 0);
        server.shutdown().unwrap();
    }
}
