//! TEMPORARY M9 experiment. Not for `main`.
//!
//! Answers just enough after pairing to learn what an Apple sender asks for:
//! `/fp-setup`, `ekey` and stream types. It never decrypts or plays media and
//! prints only fixed names, never values from the sender.
use crate::control::native::label;
use crate::transport::native::write_by;
use cidermill_airplay::cipher::EncryptedTransport;
use std::{
    io::{self, Read},
    net::{IpAddr, TcpListener, TcpStream, UdpSocket},
    time::{Duration, Instant},
};

const LIMIT: usize = 64 * 1024;

/// Set by probe mode, so the parser may name the headers a sender uses.
pub static HEADERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Header names only. `User-Agent` also keeps its value: it is a software version.
/// So does the list of PIN lengths, if it is only digits and separators.
pub fn note_header(name: &str, value: &str) {
    if HEADERS.load(std::sync::atomic::Ordering::Relaxed) {
        let name: String = name.chars().take(48).collect();
        if name.eq_ignore_ascii_case("User-Agent") {
            note(&format!(
                "header {name}: {}",
                value.chars().take(48).collect::<String>()
            ));
        } else if name.eq_ignore_ascii_case("X-Apple-SupportedPINLengths")
            && value.len() <= 16
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || b", ;-[]".contains(&b))
        {
            note(&format!("header {name}: {value}"));
        } else {
            note(&format!("header {name}"));
        }
    }
}

/// Extra plaintext reply headers from `OPENPLAYD_PROBE_REPLY`, separated by `|`,
/// to learn which one tells a sender the PIN length. Empty outside probe mode.
pub fn reply_headers() -> String {
    if !HEADERS.load(std::sync::atomic::Ordering::Relaxed) {
        return String::new();
    }
    let extra = std::env::var("OPENPLAYD_PROBE_REPLY").unwrap_or_default();
    extra
        .split('|')
        .filter(|h| h.contains(": ") && !h.contains(['\r', '\n']))
        .map(|h| format!("{h}\r\n"))
        .collect()
}

/// The probe's feature word, plus one bit named in `OPENPLAYD_PROBE_BIT`.
/// Only non-FairPlay authentication bits are allowed. Nothing implements them:
/// the point is to see what a sender asks for after it pairs.
pub fn features() -> u64 {
    let bit = std::env::var("OPENPLAYD_PROBE_BIT").ok();
    let extra = match bit.as_deref() {
        Some("23") => 1 << 23,
        Some("26") => 1 << 26,
        Some("51") => 1 << 51,
        _ => 0,
    };
    let base = if std::env::var_os("OPENPLAYD_PROBE_MINIMAL").is_some() {
        crate::discovery::native::FEATURES | 1 << 7 | 1 << 30 | 1 << 40
    } else {
        crate::discovery::native::PROBE_FEATURES
    };
    base | extra
}

pub fn note(text: &str) {
    eprintln!("probe: {text}");
}

fn describe_setup(body: &[u8]) -> Vec<u64> {
    let Ok(plist::Value::Dictionary(dict)) = plist::Value::from_reader(io::Cursor::new(body))
    else {
        note("SETUP body is not a plist dictionary");
        return Vec::new();
    };
    let streams: Vec<u64> = dict
        .get("streams")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|s| s.as_dictionary()?.get("type")?.as_unsigned_integer())
        .collect();
    if streams.is_empty() {
        for key in ["ekey", "eiv", "isScreenMirroringSession", "timingProtocol"] {
            let present = if dict.contains_key(key) {
                "present"
            } else {
                "absent"
            };
            note(&format!("session SETUP {key}: {present}"));
        }
    } else {
        note(&format!("stream SETUP types: {streams:?}"));
    }
    streams
}

fn reply(cseq: &str, status: &str, body: &[u8]) -> Vec<u8> {
    let mut wire = format!("RTSP/1.0 {status}\r\nCSeq: {cseq}\r\n");
    if !body.is_empty() {
        wire.push_str("Content-Type: application/x-apple-binary-plist\r\n");
    }
    wire.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    let mut wire = wire.into_bytes();
    wire.extend_from_slice(body);
    wire
}

/// Serves the authorized channel for at most one minute.
pub fn observe(
    mut socket: TcpStream,
    mut channel: EncryptedTransport,
    info: &[u8],
) -> io::Result<()> {
    note("PAIRED: the sender verified and switched to encryption");
    let end = Instant::now() + Duration::from_secs(60);
    let local: IpAddr = socket.local_addr()?.ip();
    // Held open so the ports in the session reply stay reachable.
    let events = TcpListener::bind((local, 0))?;
    let timing = UdpSocket::bind((local, 0))?;
    let mut plain = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        while let Some(frame) = channel
            .open_next()
            .map_err(|_| io::ErrorKind::InvalidData)?
        {
            plain.extend_from_slice(&frame);
        }
        while let Some(at) = plain.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&plain[..at]).into_owned();
            let header = |name: &str| {
                head.lines().skip(1).find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
                })
            };
            let length: usize = header("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            if length > LIMIT {
                note("request body over the limit");
                return Ok(());
            }
            if plain.len() < at + 4 + length {
                break;
            }
            let name = label(head.as_bytes());
            note(&format!("encrypted request: {name}, {length} body bytes"));
            for (key, value) in head.lines().skip(1).filter_map(|l| l.split_once(':')) {
                note_header(key, value.trim());
            }
            let body = plain[at + 4..at + 4 + length].to_vec();
            plain.drain(..at + 4 + length);
            let cseq: String = header("cseq")
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_digit)
                .take(10)
                .collect();
            let mut done = false;
            let response = if name.starts_with("GET /info ") {
                reply(&cseq, "200 OK", info)
            } else if name.starts_with("SETUP ") {
                if describe_setup(&body).is_empty() {
                    let mut dict = plist::Dictionary::new();
                    dict.insert("eventPort".into(), events.local_addr()?.port().into());
                    dict.insert("timingPort".into(), timing.local_addr()?.port().into());
                    let mut out = Vec::new();
                    plist::Value::Dictionary(dict)
                        .to_writer_binary(&mut out)
                        .map_err(|_| io::ErrorKind::InvalidData)?;
                    reply(&cseq, "200 OK", &out)
                } else {
                    // The experiment ends here. No media is accepted.
                    done = true;
                    reply(&cseq, "501 Not Implemented", b"")
                }
            } else if name.contains("-setup") {
                done = true;
                reply(&cseq, "404 Not Found", b"")
            } else {
                reply(&cseq, "200 OK", b"")
            };
            let sealed = channel
                .seal(&response)
                .map_err(|_| io::ErrorKind::InvalidData)?;
            write_by(
                &mut socket,
                &sealed,
                end.min(Instant::now() + Duration::from_secs(5)),
            )?;
            if done {
                note("end of experiment for this connection");
                return Ok(());
            }
        }
        let remaining = end.saturating_duration_since(Instant::now());
        if remaining.is_zero() || plain.len() > 2 * LIMIT {
            note("observation window closed");
            return Ok(());
        }
        socket.set_read_timeout(Some(remaining))?;
        match socket.read(&mut chunk) {
            Ok(0) => {
                note("sender closed the encrypted connection");
                return Ok(());
            }
            Ok(n) => channel.push(&chunk[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) => {}
            Err(e) => return Err(e),
        }
    }
}
