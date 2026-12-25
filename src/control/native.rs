//! Bounded plaintext requests a native sender makes before it is authorized.
//! Independent of sockets and of the bodyless probe. Bodies are opaque here.
use std::{fmt, ops::RangeInclusive};

/// Largest header, including its terminator.
pub const HEADER_LIMIT: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// A Mac sends `OPTIONS *` before anything else.
    Options,
    Info,
    PinStart,
    PairSetup,
    PairVerify,
    /// This and every later route need [`Decoder::mirroring`].
    FairPlaySetup,
    Setup,
    Record,
    GetParameter,
    SetParameter,
    Feedback,
    Teardown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    OctetStream,
    BinaryPlist,
    #[cfg_attr(
        not(feature = "mirroring"),
        allow(dead_code, reason = "only mirroring replies use it")
    )]
    Parameters,
}

/// Validated decimal digits, echoed as received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CSeq(String);

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub route: Route,
    /// Present only for a pairing route whose body is not empty.
    pub content_type: Option<MediaType>,
    pub cseq: CSeq,
    pub body: Vec<u8>,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("route", &self.route)
            .field("content_type", &self.content_type)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    BadRequest,
    TooLarge,
    UnsupportedMediaType,
    AuthorizationRequired,
    InternalError,
    NotImplemented,
    Unavailable,
}

/// A terminal refusal. It carries no sender data except a validated CSeq.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reject {
    pub status: Status,
    pub cseq: Option<CSeq>,
}

pub struct Response {
    status: Status,
    body: Option<(MediaType, Vec<u8>)>,
}

impl Route {
    const ALL: [Self; 5] = [
        Self::Options,
        Self::Info,
        Self::PinStart,
        Self::PairSetup,
        Self::PairVerify,
    ];

    const MIRROR: [Self; 7] = [
        Self::FairPlaySetup,
        Self::Setup,
        Self::Record,
        Self::GetParameter,
        Self::SetParameter,
        Self::Feedback,
        Self::Teardown,
    ];

    fn is_mirror(self) -> bool {
        Self::MIRROR.contains(&self)
    }

    fn matches(self, method: &str, path: &str) -> bool {
        // Senders put their own session number after the scheme.
        let path_matches = match self.path() {
            "rtsp://" => path.starts_with("rtsp://"),
            exact => path == exact,
        };
        self.method() == method && path_matches
    }

    fn body_len(self) -> RangeInclusive<usize> {
        match self {
            Self::Info => 0..=1024,
            Self::Options | Self::PinStart => 0..=0,
            Self::PairSetup | Self::PairVerify => 1..=4096,
            Self::FairPlaySetup => 16..=164,
            Self::Setup => 1..=4096,
            Self::Record | Self::GetParameter | Self::SetParameter => 0..=1024,
            Self::Feedback | Self::Teardown => 0..=1024,
        }
    }

    fn accepts(self, media: MediaType) -> bool {
        match self {
            Self::Info => media == MediaType::BinaryPlist,
            Self::Options | Self::PinStart => false,
            // Recorded senders label a TLV8 setup body as a binary plist.
            Self::PairSetup => true,
            Self::PairVerify => media == MediaType::OctetStream,
            // Not checked: each handler validates the body itself.
            _ => false,
        }
    }

    pub fn method(self) -> &'static str {
        match self {
            Self::Options => "OPTIONS",
            Self::Info => "GET",
            Self::PinStart | Self::PairSetup | Self::PairVerify => "POST",
            Self::FairPlaySetup | Self::Feedback => "POST",
            Self::Setup => "SETUP",
            Self::Record => "RECORD",
            Self::GetParameter => "GET_PARAMETER",
            Self::SetParameter => "SET_PARAMETER",
            Self::Teardown => "TEARDOWN",
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::Options => "*",
            Self::Info => "/info",
            Self::PinStart => "/pair-pin-start",
            Self::PairSetup => "/pair-setup",
            Self::PairVerify => "/pair-verify",
            Self::FairPlaySetup => "/fp-setup",
            Self::Feedback => "/feedback",
            Self::Setup
            | Self::Record
            | Self::GetParameter
            | Self::SetParameter
            | Self::Teardown => "rtsp://",
        }
    }
}

impl MediaType {
    const ALL: [Self; 2] = [Self::OctetStream, Self::BinaryPlist];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OctetStream => "application/octet-stream",
            Self::BinaryPlist => "application/x-apple-binary-plist",
            Self::Parameters => "text/parameters",
        }
    }
}

impl Status {
    fn line(self) -> &'static str {
        match self {
            Self::Ok => "200 OK",
            Self::BadRequest => "400 Bad Request",
            Self::TooLarge => "413 Request Entity Too Large",
            Self::UnsupportedMediaType => "415 Unsupported Media Type",
            Self::AuthorizationRequired => "470 Connection Authorization Required",
            Self::InternalError => "500 Internal Server Error",
            Self::NotImplemented => "501 Not Implemented",
            Self::Unavailable => "503 Service Unavailable",
        }
    }
}

impl Response {
    pub fn empty(status: Status) -> Self {
        Self { status, body: None }
    }

    pub fn with_body(status: Status, media: MediaType, body: Vec<u8>) -> Self {
        Self {
            status,
            body: Some((media, body)),
        }
    }

    pub fn encode(&self, cseq: Option<&CSeq>) -> Vec<u8> {
        let mut head = format!("RTSP/1.0 {}\r\n", self.status.line());
        if let Some(CSeq(digits)) = cseq {
            head.push_str(&format!("CSeq: {digits}\r\n"));
        }
        let mut body: &[u8] = &[];
        if let Some((media, bytes)) = &self.body {
            head.push_str(&format!("Content-Type: {}\r\n", media.as_str()));
            body = bytes;
        }
        head.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
        let mut wire = head.into_bytes();
        wire.extend_from_slice(body);
        wire
    }
}

struct Head {
    route: Route,
    content_type: Option<MediaType>,
    cseq: CSeq,
    length: usize,
}

impl Head {
    fn parse(bytes: &[u8], mirroring: bool) -> Result<Self, Reject> {
        let fields = Fields::parse(bytes).ok_or(Reject {
            status: Status::BadRequest,
            cseq: None,
        })?;
        let cseq = CSeq(fields.cseq.to_owned());
        let reject = |status| Reject {
            status,
            cseq: Some(cseq.clone()),
        };
        let route = Route::ALL
            .into_iter()
            .chain(Route::MIRROR.into_iter().filter(|_| mirroring))
            .find(|r| r.matches(fields.method, fields.path))
            .ok_or_else(|| reject(Status::AuthorizationRequired))?;
        if fields.length > *route.body_len().end() {
            return Err(reject(Status::TooLarge));
        }
        if fields.length < *route.body_len().start() {
            return Err(reject(Status::BadRequest));
        }
        let mut content_type = None;
        if fields.length != 0 && !route.is_mirror() {
            content_type = MediaType::ALL.into_iter().find(|m| {
                route.accepts(*m)
                    && fields
                        .content_type
                        .is_some_and(|value| value.eq_ignore_ascii_case(m.as_str()))
            });
            if content_type.is_none() {
                return Err(reject(Status::UnsupportedMediaType));
            }
        }
        Ok(Self {
            route,
            content_type,
            length: fields.length,
            cseq,
        })
    }
}

/// Syntactically valid header fields, before any route policy.
struct Fields<'a> {
    method: &'a str,
    path: &'a str,
    cseq: &'a str,
    length: usize,
    content_type: Option<&'a str>,
}

impl<'a> Fields<'a> {
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?.strip_suffix("\r\n\r\n")?;
        let mut lines = text.split("\r\n");
        let line = lines.next()?;
        let mut parts = line.split(' ');
        let (method, path, "RTSP/1.0", None) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next())
        else {
            return None;
        };
        if method.is_empty() || path.is_empty() || line.bytes().any(|b| b.is_ascii_control()) {
            return None;
        }
        let (mut cseq, mut length, mut content_type) = (None, None, None);
        for line in lines {
            let (name, value) = line.split_once(':')?;
            if name.is_empty()
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
            {
                return None;
            }
            let value = value.trim_matches([' ', '\t']);
            let slot = if name.eq_ignore_ascii_case("CSeq") {
                &mut cseq
            } else if name.eq_ignore_ascii_case("Content-Length") {
                &mut length
            } else if name.eq_ignore_ascii_case("Content-Type") {
                &mut content_type
            } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
                return None;
            } else {
                continue;
            };
            if slot.replace(value).is_some() {
                return None;
            }
        }
        let digits = |value: &str| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
        let cseq = cseq.filter(|v| digits(v) && v.parse::<u32>().is_ok())?;
        let length = length.unwrap_or("0");
        if !digits(length) || (length.len() > 1 && length.starts_with('0')) {
            return None;
        }
        Some(Self {
            method,
            path,
            cseq,
            // Only overflow can fail here, and it exceeds every route's limit.
            length: length.parse().unwrap_or(usize::MAX),
            content_type,
        })
    }
}

/// Incremental parser. Push at most one socket read between `next_request`
/// calls: complete requests are drained before more bytes are needed.
#[derive(Default)]
pub struct Decoder {
    buffer: Vec<u8>,
    /// Accepted header whose body is still arriving.
    head: Option<Head>,
    rejected: Option<Reject>,
    mirroring: bool,
}

impl Decoder {
    /// Also accepts mirroring requests. Only for an authorized connection.
    #[cfg_attr(
        not(feature = "mirroring"),
        allow(dead_code, reason = "only mirroring sessions use it")
    )]
    pub fn mirroring() -> Self {
        Self {
            mirroring: true,
            ..Self::default()
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if self.rejected.is_none() {
            self.buffer.extend_from_slice(bytes);
        }
    }

    /// Whether no byte of another request has arrived.
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty() && self.head.is_none()
    }

    /// The next complete request, or `None` until more bytes arrive. A
    /// rejection is permanent and discards everything buffered.
    pub fn next_request(&mut self) -> Result<Option<Request>, Reject> {
        if let Some(reject) = &self.rejected {
            return Err(reject.clone());
        }
        self.advance().inspect_err(|reject| {
            self.buffer = Vec::new();
            self.rejected = Some(reject.clone());
        })
    }

    fn advance(&mut self) -> Result<Option<Request>, Reject> {
        if self.head.is_none() {
            let window = &self.buffer[..self.buffer.len().min(HEADER_LIMIT)];
            let Some(at) = window.windows(4).position(|w| w == b"\r\n\r\n") else {
                if window.len() == HEADER_LIMIT {
                    return Err(Reject {
                        status: Status::BadRequest,
                        cseq: None,
                    });
                }
                return Ok(None);
            };
            self.head = Some(Head::parse(&self.buffer[..at + 4], self.mirroring)?);
            self.buffer.drain(..at + 4);
        }
        let buffered = self.buffer.len();
        let Some(head) = self.head.take_if(|head| head.length <= buffered) else {
            return Ok(None);
        };
        Ok(Some(Request {
            route: head.route,
            content_type: head.content_type,
            cseq: head.cseq,
            body: self.buffer.drain(..head.length).collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OCTETS: &str = "Content-Type: application/octet-stream\r\n";
    const PLIST: &str = "Content-Type: application/x-apple-binary-plist\r\n";
    const VALID: &[u8] = b"GET /info RTSP/1.0\r\nCSeq: 9\r\n\r\n";

    fn wire(line: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut bytes = format!(
            "{line} RTSP/1.0\r\nCSeq: 07\r\n{headers}Content-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        bytes.extend_from_slice(body);
        bytes
    }

    fn one(bytes: &[u8]) -> Result<Option<Request>, Reject> {
        let mut decoder = Decoder::default();
        decoder.push(bytes);
        decoder.next_request()
    }

    fn status(bytes: &[u8]) -> Status {
        one(bytes).unwrap_err().status
    }

    #[test]
    fn recorded_shapes_survive_every_split() {
        let cases = [
            ("GET /info", PLIST, Route::Info, 70),
            ("POST /pair-verify", OCTETS, Route::PairVerify, 37),
            ("POST /pair-setup", PLIST, Route::PairSetup, 9),
            ("POST /pair-setup", OCTETS, Route::PairSetup, 457),
            ("POST /pair-pin-start", "", Route::PinStart, 0),
            ("GET /info", "", Route::Info, 0),
        ];
        let mut bytes = Vec::new();
        for (line, headers, _, len) in cases {
            bytes.extend(wire(line, headers, &vec![b'\n'; len]));
        }
        for split in 0..=bytes.len() {
            let mut decoder = Decoder::default();
            let mut seen = Vec::new();
            for part in [&bytes[..split], &bytes[split..]] {
                decoder.push(part);
                while let Some(request) = decoder.next_request().unwrap() {
                    assert_eq!(request.cseq, CSeq("07".into()));
                    assert_eq!(request.content_type.is_some(), !request.body.is_empty());
                    assert!(request.body.iter().all(|b| *b == b'\n'));
                    seen.push((request.route, request.body.len()));
                }
            }
            assert_eq!(seen, cases.map(|(_, _, route, len)| (route, len)));
            assert!(decoder.is_empty());
        }
    }

    #[test]
    fn exact_body_limit_and_one_over() {
        for (line, headers, limit) in [
            ("GET /info", PLIST, 1024),
            ("POST /pair-setup", OCTETS, 4096),
            ("POST /pair-verify", OCTETS, 4096),
            ("POST /pair-pin-start", "", 0),
        ] {
            let exact = one(&wire(line, headers, &vec![0; limit])).unwrap().unwrap();
            assert_eq!(exact.body.len(), limit);
            // Only the header is supplied: rejection cannot depend on the body.
            for length in [(limit + 1).to_string(), "9".repeat(40)] {
                let head = format!(
                    "{line} RTSP/1.0\r\nCSeq: 07\r\n{headers}Content-Length: {length}\r\n\r\n"
                );
                let mut decoder = Decoder::default();
                decoder.push(head.as_bytes());
                let reject = decoder.next_request().unwrap_err();
                assert_eq!(reject.status, Status::TooLarge);
                assert_eq!(reject.cseq, Some(CSeq("07".into())));
                assert!(decoder.buffer.capacity() <= HEADER_LIMIT);
            }
        }
    }

    #[test]
    fn exact_header_limit_and_one_over() {
        let build = |total: usize| {
            let start = "GET /info RTSP/1.0\r\nCSeq: 1\r\nX: ";
            format!("{start}{}\r\n\r\n", "a".repeat(total - start.len() - 4)).into_bytes()
        };
        assert!(one(&build(HEADER_LIMIT)).unwrap().is_some());
        assert_eq!(status(&build(HEADER_LIMIT + 1)), Status::BadRequest);
        assert_eq!(status(&[b'a'; HEADER_LIMIT]), Status::BadRequest);
        assert_eq!(one(&[b'a'; HEADER_LIMIT - 1]), Ok(None));
    }

    #[test]
    fn ambiguous_framing_is_terminal() {
        for headers in [
            "CSeq: 1\r\nContent-Length: 0\r\nContent-Length: 0",
            "CSeq: 1\r\nContent-Length: 0\r\ncontent-length: 5",
            "CSeq: 1\r\nContent-Length: +1",
            "CSeq: 1\r\nContent-Length: -1",
            "CSeq: 1\r\nContent-Length: 01",
            "CSeq: 1\r\nContent-Length: 1, 1",
            "CSeq: 1\r\nContent-Length:",
            "CSeq: 1\r\nTransfer-Encoding: chunked",
            "CSeq: 1\r\nContent-Type: a\r\nContent-Type: a",
            "CSeq: 1\r\nCSeq: 1",
            "CSeq: 4294967296",
            "CSeq: +1",
            "CSeq:",
            "X: 1",
            "CSeq: 1\r\nContent-Length : 0",
            "CSeq: 1\r\n folded",
            "CSeq: 1\r\nX: a\nContent-Length: 5",
            "CSeq: 1\r\nX: a\0",
        ] {
            let mut decoder = Decoder::default();
            decoder.push(format!("GET /info RTSP/1.0\r\n{headers}\r\n\r\n").as_bytes());
            decoder.push(VALID);
            let reject = Reject {
                status: Status::BadRequest,
                cseq: None,
            };
            assert_eq!(decoder.next_request(), Err(reject.clone()), "{headers:?}");
            decoder.push(VALID);
            assert_eq!(decoder.next_request(), Err(reject), "{headers:?}");
        }
        for line in [
            "GET /info HTTP/1.1",
            "GET  /info RTSP/1.0",
            "GET /info RTSP/1.0 x",
            "GET /info\nRTSP/1.0",
            "",
        ] {
            let bytes = format!("{line}\r\nCSeq: 1\r\n\r\n");
            assert_eq!(status(bytes.as_bytes()), Status::BadRequest, "{line:?}");
        }
        assert_eq!(
            status(b"GET /\xff RTSP/1.0\r\nCSeq: 1\r\n\r\n"),
            Status::BadRequest
        );
    }

    #[test]
    fn routes_and_media_types_are_closed() {
        for line in [
            "POST /fp-setup",
            "POST /info",
            "GET /pair-setup",
            "GET /info?x",
            "GET /info/",
            "get /info",
            "SETUP rtsp://127.0.0.1/1",
        ] {
            let bytes = wire(line, OCTETS, b"x");
            assert_eq!(status(&bytes), Status::AuthorizationRequired, "{line}");
        }
        for (line, headers) in [
            ("GET /info", OCTETS),
            ("POST /pair-verify", PLIST),
            ("POST /pair-setup", ""),
            ("POST /pair-setup", "Content-Type: application/json\r\n"),
            (
                "POST /pair-setup",
                "Content-Type: application/octet-stream; a=b\r\n",
            ),
        ] {
            let bytes = wire(line, headers, b"x");
            assert_eq!(status(&bytes), Status::UnsupportedMediaType, "{line}");
        }
        for line in ["POST /pair-setup", "POST /pair-verify"] {
            assert_eq!(status(&wire(line, OCTETS, b"")), Status::BadRequest);
        }
    }

    #[test]
    fn debug_output_omits_the_body() {
        let request = one(&wire("POST /pair-setup", OCTETS, b"CANARY"))
            .unwrap()
            .unwrap();
        let shown = format!("{request:?}");
        assert!(!shown.contains("CANARY") && !shown.contains("67, 65"));
    }

    #[test]
    fn responses_have_exact_framing() {
        let cseq = CSeq("007".into());
        let body = Response::with_body(Status::Ok, MediaType::OctetStream, b"\x06\x01\x02".into());
        assert_eq!(
            body.encode(Some(&cseq)),
            b"RTSP/1.0 200 OK\r\nCSeq: 007\r\nContent-Type: application/octet-stream\r\nContent-Length: 3\r\n\r\n\x06\x01\x02"
        );
        assert_eq!(
            Response::empty(Status::BadRequest).encode(None),
            b"RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
        );
        for (status, line) in [
            (Status::TooLarge, "413 Request Entity Too Large"),
            (Status::UnsupportedMediaType, "415 Unsupported Media Type"),
            (
                Status::AuthorizationRequired,
                "470 Connection Authorization Required",
            ),
            (Status::InternalError, "500 Internal Server Error"),
            (Status::Unavailable, "503 Service Unavailable"),
        ] {
            let bytes = Response::empty(status).encode(Some(&cseq));
            assert!(bytes.starts_with(format!("RTSP/1.0 {line}\r\nCSeq: 007\r\n").as_bytes()));
        }
    }

    #[test]
    fn mirroring_routes_need_the_mirroring_decoder() {
        for (line, len, route) in [
            ("POST /fp-setup", 16, Route::FairPlaySetup),
            ("SETUP rtsp://192.0.2.1/7", 558, Route::Setup),
            ("RECORD rtsp://192.0.2.1/7", 0, Route::Record),
            ("GET_PARAMETER rtsp://192.0.2.1/7", 8, Route::GetParameter),
            ("SET_PARAMETER rtsp://192.0.2.1/7", 20, Route::SetParameter),
            ("POST /feedback", 0, Route::Feedback),
            ("TEARDOWN rtsp://192.0.2.1/7", 0, Route::Teardown),
        ] {
            let bytes = wire(line, "", &vec![b'x'; len]);
            assert_eq!(status(&bytes), Status::AuthorizationRequired, "{line}");
            let mut decoder = Decoder::mirroring();
            decoder.push(&bytes);
            let request = decoder.next_request().unwrap().unwrap();
            assert_eq!((request.route, request.body.len()), (route, len));
        }
        for (line, len, expected) in [
            ("SETUP /info", 1, Status::AuthorizationRequired),
            ("SETUP rtsp://x/1", 4097, Status::TooLarge),
            ("SETUP rtsp://x/1", 0, Status::BadRequest),
            ("POST /fp-setup", 165, Status::TooLarge),
        ] {
            let mut decoder = Decoder::mirroring();
            decoder.push(&wire(line, "", &vec![0; len]));
            assert_eq!(decoder.next_request().unwrap_err().status, expected);
        }
    }
}
