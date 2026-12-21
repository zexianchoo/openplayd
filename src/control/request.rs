#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Method<'a> {
    Options,
    Other(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Target<'a> {
    Asterisk,
    Resource(&'a str),
}

pub(crate) struct Request<'a> {
    pub method: Method<'a>,
    pub target: Target<'a>,
    pub seq: &'a str,
    pub length: usize,
    pub content_type: Option<&'a str>,
    pub transport: Option<&'a str>,
    pub session: Option<&'a str>,
}

#[derive(Debug)]
pub(crate) enum ParseError {
    RequestLine,
    Header,
    Sequence,
    Framing,
}

impl<'a> Request<'a> {
    pub(crate) fn parse(frame: &'a [u8]) -> Result<Self, ParseError> {
        Self::parse_with_policy(frame, false)
    }

    pub(crate) fn parse_ingress(frame: &'a [u8]) -> Result<Self, ParseError> {
        Self::parse_with_policy(frame, true)
    }

    fn parse_with_policy(frame: &'a [u8], ingress: bool) -> Result<Self, ParseError> {
        use ParseError::*;

        let mut lines = std::str::from_utf8(frame)
            .map_err(|_| Header)?
            .strip_suffix("\r\n\r\n")
            .ok_or(Framing)?
            .split("\r\n");
        let line = lines.next().ok_or(RequestLine)?;
        let mut parts = line.split(' ');
        let (Some(method), Some(target), Some("RTSP/1.0"), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(RequestLine);
        };
        if method.is_empty() || target.is_empty() || line.bytes().any(|b| b.is_ascii_control()) {
            return Err(RequestLine);
        }
        let method = match method {
            "OPTIONS" => Method::Options,
            other => Method::Other(other),
        };
        let target = match target {
            "*" => Target::Asterisk,
            resource => Target::Resource(resource),
        };

        let mut seq = None;
        let mut length = None;
        let mut content_type = None;
        let mut transport = None;
        let mut session = None;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(Header)?;
            if name.is_empty()
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || value.contains(['\r', '\n'])
            {
                return Err(Header);
            }
            let value = value.trim_matches([' ', '\t']);
            if name.eq_ignore_ascii_case("CSeq") {
                if seq.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Sequence);
                }
                // Check the numeric range but echo the original digits, including leading zeros.
                value.parse::<u32>().map_err(|_| Sequence)?;
                seq = Some(value);
            } else if name.eq_ignore_ascii_case("Content-Length") {
                if length.is_some()
                    || value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(Framing);
                }
                let size = value.parse::<usize>().map_err(|_| Framing)?;
                if size > 4096
                    || (value != "0" && !(ingress && method == Method::Other("ANNOUNCE")))
                {
                    return Err(Framing);
                }
                length = Some(size);
            } else if ingress && name.eq_ignore_ascii_case("Content-Type") {
                if content_type.replace(value).is_some() {
                    return Err(Header);
                }
            } else if ingress && name.eq_ignore_ascii_case("Transport") {
                if transport.replace(value).is_some() {
                    return Err(Header);
                }
            } else if ingress && name.eq_ignore_ascii_case("Session") {
                if session.replace(value).is_some() {
                    return Err(Header);
                }
            } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
                return Err(Framing);
            }
        }
        Ok(Self {
            method,
            target,
            seq: seq.ok_or(Sequence)?,
            length: length.unwrap_or_default(),
            content_type,
            transport,
            session,
        })
    }
}

#[test]
fn reject_ambiguous_framing() {
    for headers in [
        "CSeq: -1",
        "CSeq: +1",
        "CSeq:",
        "CSeq: 4294967296",
        "CSeq: 1\r\ncseq: 2",
        "CSeq: 1\r\nTransfer-Encoding: chunked",
        "CSeq: 1\r\nContent-Length: 0\r\nContent-Length: 0",
        "X-Test: 0",
    ] {
        assert!(
            Request::parse(format!("OPTIONS * RTSP/1.0\r\n{headers}\r\n\r\n").as_bytes()).is_err()
        );
    }
}

#[test]
fn typed_method_and_target_borrow_the_frame() {
    let request = Request::parse(b"PLAY /local RTSP/1.0\r\nCSeq:\t000 \r\n\r\n").unwrap();
    assert_eq!(request.method, Method::Other("PLAY"));
    assert_eq!(request.target, Target::Resource("/local"));
    assert_eq!(request.seq, "000");
}
