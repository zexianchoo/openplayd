use std::io::{self, Write};

pub struct Request<'a> {
    method: &'a str,
    seq: &'a str,
}

pub fn parse(frame: &[u8]) -> Option<Request<'_>> {
    let mut lines = std::str::from_utf8(frame)
        .ok()?
        .strip_suffix("\r\n\r\n")?
        .split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?;
    if method.is_empty()
        || first.next()?.is_empty()
        || first.next()? != "RTSP/1.0"
        || first.next().is_some()
    {
        return None;
    }
    let mut seq = None;
    let mut has_length = false;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.contains(['\r', '\n'])
        {
            return None;
        }
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("CSeq") {
            if seq.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            value.parse::<u32>().ok()?;
            seq = Some(value);
        } else if name.eq_ignore_ascii_case("Content-Length") {
            if has_length || value != "0" {
                return None;
            }
            has_length = true;
        } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
            return None;
        }
    }
    Some(Request { method, seq: seq? })
}

impl Request<'_> {
    pub fn respond(&self, mut output: impl Write) -> io::Result<()> {
        let status = if self.method == "OPTIONS" {
            "200 OK"
        } else {
            "501 Not Implemented"
        };
        write!(
            output,
            "RTSP/1.0 {status}\r\nCSeq: {}\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n",
            self.seq
        )
    }
}

#[test]
fn reject_ambiguous_framing() {
    for headers in [
        "CSeq: -1",
        "CSeq: 4294967296",
        "CSeq: 1\r\ncseq: 2",
        "CSeq: 1\r\nTransfer-Encoding: chunked",
        "CSeq: 1\r\nContent-Length: 0\r\nContent-Length: 0",
        "X-Test: 0",
    ] {
        assert!(parse(format!("OPTIONS * RTSP/1.0\r\n{headers}\r\n\r\n").as_bytes()).is_none());
    }
}
