use std::{
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    thread,
    time::Duration,
};
#[test]
fn informational_switches_never_start_the_receiver() {
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_openplayd"))
            .args(args)
            .output()
            .unwrap()
    };
    for flag in ["-v", "--version", "-h", "--help"] {
        let info = run(&[flag]);
        assert!(info.status.success() && info.stderr.is_empty());
        let text = String::from_utf8(info.stdout).unwrap();
        if flag == "-v" || flag == "--version" {
            assert_eq!(text, concat!("openplayd ", env!("CARGO_PKG_VERSION"), "\n"));
        } else {
            for token in ["--port", "--receive", "--sessions", "--hls", "UxPlay"] {
                assert!(text.contains(token));
            }
            assert_eq!(text.contains("--advertise"), cfg!(feature = "discovery"));
        }
        let mixed = run(&[flag, "synthetic-marker"]);
        assert!(!mixed.status.success() && mixed.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&mixed.stderr).contains("synthetic-marker"));
    }
}

#[test]
fn checks_video_targets_without_starting_a_receiver() {
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_openplayd"))
            .arg("--check-video")
            .args(args)
            .output()
            .unwrap()
    };
    let ok = run(&[
        "--mirror-video",
        "1280x720@60:24,overscan",
        "--direct-video",
        "1920x1080",
    ]);
    assert!(ok.status.success() && ok.stderr.is_empty());
    let text = String::from_utf8(ok.stdout).unwrap();
    assert!(text.contains("Mirror target 1280x720 refresh=60Hz fps=24 overscan=true"));
    assert!(text.contains("Direct target 1920x1080 refresh=60Hz fps=30 overscan=false"));
    assert_eq!(
        text.matches("selected=60Hz confirmed=unknown fallback=false")
            .count(),
        2
    );
    let display = run(&[
        "--mirror-video",
        "1280x720@60:24,overscan,fullscreen,reports",
    ]);
    assert!(display.status.success());
    assert!(
        String::from_utf8(display.stdout)
            .unwrap()
            .contains("fullscreen=true reports=true")
    );
    let video = run(&["--direct-video", "1280x720,decoder=software,bt709,rgb=full"]);
    assert!(video.status.success());
    let summary = String::from_utf8(video.stdout).unwrap();
    for field in ["decoder=Software", "bt709: true", "rgb: Full"] {
        assert!(summary.contains(field));
    }
    let high = run(&[
        "--mirror-video",
        "1280x720@144:24",
        "--direct-video",
        "1920x1080@240:30",
    ]);
    assert!(high.status.success() && high.stderr.is_empty());
    let summary = String::from_utf8(high.stdout).unwrap();
    assert!(summary.contains("Mirror target 1280x720 refresh=144Hz fps=24"));
    assert!(summary.contains("Direct target 1920x1080 refresh=240Hz fps=30"));
    assert_eq!(
        summary
            .matches("selected=60Hz confirmed=unknown fallback=true")
            .count(),
        2
    );
    for value in [
        "1280x720@144:31",
        "1280x720@240:240",
        "1280x720@240:60",
        "1280x720@256:24",
        "1280x720@0:24",
        "1280x720@240,display=1",
        "1280x720,reports",
        "1280x720,display=1",
        "1280x720,decoder=videotoolbox",
        "1280x720,decoder=v4l2",
        "1280x720,rgb=full,rgb=off",
        "synthetic-marker",
        "3840x2160",
        "1280x720:256",
        "1280x720,overscan",
    ] {
        let bad = run(&["--direct-video", value]);
        assert!(!bad.status.success() && bad.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&bad.stderr).contains(value));
    }
}

fn exchange(bytes: &[u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let server = thread::spawn(move || openplayd::serve(listener.accept().unwrap().0));
    client.write_all(bytes).unwrap();
    client.shutdown(Shutdown::Write).unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    server.join().unwrap().unwrap();
    reply
}
#[test]
fn pipelined_requests() {
    let reply =
        exchange(b"OPTIONS * RTSP/1.0\r\ncseq: 01\r\n\r\nPLAY * RTSP/1.0\r\nCSeq: 2\r\n\r\n");
    assert_eq!(
        reply,
        concat!(
            "RTSP/1.0 200 OK\r\nCSeq: 01\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n",
            "RTSP/1.0 501 Not Implemented\r\nCSeq: 2\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n"
        )
    );
}
#[test]
fn rejects_payload_and_closes() {
    assert_eq!(
        exchange(b"OPTIONS * RTSP/1.0\r\nCSeq: 3\r\nContent-Length: 1\r\n\r\n"),
        "RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
    );
}

#[test]
fn proposed_set_parameter_payloads_remain_disabled() {
    let header = "SET_PARAMETER /local RTSP/1.0\r\nCSeq: 4\r\nContent-Type: text/parameters\r\n";
    for length in [0, 1, 4096, 4097] {
        let request = format!("{header}Content-Length: {length}\r\n\r\n");
        let expected = if length == 0 {
            "RTSP/1.0 501 Not Implemented\r\nCSeq: 4\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n"
        } else {
            "RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
        };
        assert_eq!(exchange(request.as_bytes()), expected, "length {length}");
    }
}

#[test]
fn header_budget() {
    assert!(exchange(&[b'x'; 16384]).is_empty());
}

#[test]
fn accepts_complete_headers_up_to_limit() {
    let prefix = "OPTIONS * RTSP/1.0\r\nCSeq: 4294967295\r\nX-Pad: ";
    let suffix = "\r\n\r\n";
    for size in [16383, 16384] {
        let pad = "x".repeat(size - prefix.len() - suffix.len());
        let frame = format!("{prefix}{pad}{suffix}");
        assert!(exchange(frame.as_bytes()).starts_with("RTSP/1.0 200 OK\r\nCSeq: 4294967295\r\n"));
    }
}

#[test]
fn truncated_request_never_succeeds() {
    assert_eq!(exchange(b"OPTIONS * RTSP/1.0\r\nCSeq: 7\r\n"), "");
}

#[test]
fn bare_line_break_in_target_stops_the_pipeline() {
    assert_eq!(
        exchange(b"OPTIONS *\n RTSP/1.0\r\nCSeq: 1\r\n\r\nOPTIONS * RTSP/1.0\r\nCSeq: 2\r\n\r\n"),
        "RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
    );
}

#[test]
fn ambiguous_headers_rejected_over_tcp() {
    for header in [
        "CSeq: 1\r\ncseq: 2",
        "CSeq: 4294967296",
        "CSeq: 3\r\nTransfer-Encoding: chunked",
    ] {
        let request = format!("OPTIONS * RTSP/1.0\r\n{header}\r\n\r\n");
        assert_eq!(
            exchange(request.as_bytes()),
            "RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
        );
    }
}
