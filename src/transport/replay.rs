//! T1: no sockets, sleeps or assumptions about TCP packet boundaries.
use super::{ChunkReader, run};
use std::io::{self, Read};

const PROBE: &str = "OPTIONS * RTSP/1.0\r\ncseq: 01\r\nContent-Length: 0\r\n\r\n";
const OK: &str = "RTSP/1.0 200 OK\r\nCSeq: 01\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n";
const NEXT: &str = "OPTIONS /local RTSP/1.0\r\nCSeq: 4294967295\r\n\r\n";
const NEXT_OK: &str =
    "RTSP/1.0 200 OK\r\nCSeq: 4294967295\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n";
const BAD: &str = "RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n";

struct Chunks<'a>(&'a [&'a [u8]]);

impl Read for Chunks<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some((chunk, rest)) = self.0.split_first() else {
            return Ok(0);
        };
        assert!(!chunk.is_empty() && chunk.len() <= buf.len());
        buf[..chunk.len()].copy_from_slice(chunk);
        self.0 = rest;
        Ok(chunk.len())
    }
}

impl ChunkReader for Chunks<'_> {}

fn replay(chunks: &[&[u8]]) -> String {
    let mut output = Vec::new();
    run(Chunks(chunks), &mut output).unwrap();
    String::from_utf8(output).unwrap()
}

fn every_split(input: &str, expected: &str) {
    let bytes = input.as_bytes();
    assert_eq!(replay(&[bytes]), expected);
    for at in 1..bytes.len() {
        assert_eq!(
            replay(&[&bytes[..at], &bytes[at..]]),
            expected,
            "split {at}"
        );
    }
    assert_eq!(replay(&bytes.chunks(1).collect::<Vec<_>>()), expected);
}

#[test]
fn probe_and_pipeline_are_segmentation_independent() {
    every_split(PROBE, OK);
    every_split(&format!("{PROBE}{NEXT}"), &format!("{OK}{NEXT_OK}"));
}

#[test]
fn unsupported_methods_still_obey_framing() {
    let first = "PLAY /local RTSP/1.0\r\nCSeq: 0\r\n";
    let unsupported =
        "RTSP/1.0 501 Not Implemented\r\nCSeq: 0\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n";
    every_split(
        &format!("{first}\r\n{PROBE}"),
        &format!("{unsupported}{OK}"),
    );
    every_split(&format!("{first}Content-Length: 1\r\n\r\nx{PROBE}"), BAD);
}

#[test]
fn eof_at_any_incomplete_prefix_is_silent() {
    assert_eq!(replay(&[]), "");
    for end in 1..PROBE.len() {
        let prefix = &PROBE.as_bytes()[..end];
        assert_eq!(replay(&[prefix]), "", "EOF at {end}");
        assert_eq!(replay(&[NEXT.as_bytes(), prefix]), NEXT_OK);
    }
}

#[test]
fn budget_exhaustion_does_not_wait_for_another_chunk() {
    struct ThenTimeout<'a>(&'a [u8]);
    impl Read for ThenTimeout<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.0.read(buf)
        }
    }
    impl ChunkReader for ThenTimeout<'_> {}

    let mut output = Vec::new();
    let full = [b'x'; 16384];
    let error = run(ThenTimeout(&full[..16383]), &mut output).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    run(ThenTimeout(&full), &mut output).unwrap();
    assert!(output.is_empty());
}

#[test]
fn header_budget_includes_terminator_and_resets_per_request() {
    let prefix = "OPTIONS * RTSP/1.0\r\nCSeq: 01\r\nX-Pad: ";
    for size in [16383, 16384, 16385] {
        let pad = "x".repeat(size - prefix.len() - 4);
        let input = format!("{prefix}{pad}\r\n\r\n{NEXT}");
        let expected = if size <= 16384 {
            format!("{OK}{NEXT_OK}")
        } else {
            String::new()
        };
        for width in [1, 4096, 4095] {
            assert_eq!(
                replay(&input.as_bytes().chunks(width).collect::<Vec<_>>()),
                expected,
                "header size {size}, chunk width {width}"
            );
        }
    }
    let full = [b'x'; 16384];
    let mut chunks: Vec<_> = full.chunks(4096).collect();
    assert_eq!(replay(&chunks), "");
    chunks.push(NEXT.as_bytes());
    assert_eq!(replay(&chunks), "");
}

#[test]
fn invalid_frame_is_terminal_even_with_a_buffered_probe() {
    for fields in [
        "CSeq: 1\r\ncSeQ: 2",
        "CSeq: 4294967296",
        "CSeq: 3\r\nContent-Length: 0\r\ncontent-length: 0",
        "CSeq: 4\r\nTransfer-Encoding: chunked",
        "CSeq: 5\r\nContent-Length: 1",
        "CSeq: 6\r\nContent-Length: 00",
    ] {
        every_split(
            &format!("OPTIONS * RTSP/1.0\r\n{fields}\r\n\r\n{NEXT}"),
            BAD,
        );
    }
    every_split(
        &format!("OPTIONS *\n RTSP/1.0\r\nCSeq: 7\r\n\r\n{NEXT}"),
        BAD,
    );
    every_split(&format!("OPTIONS * HTTP/1.1\r\nCSeq: 8\r\n\r\n{NEXT}"), BAD);
}
