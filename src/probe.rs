//! TEMPORARY M9 experiment. Not for `main`.
//!
//! Answers just enough after pairing to learn what an Apple sender asks for.
//! With `OPENPLAYD_PROBE_FAIRPLAY` it also answers `/fp-setup`, unwraps `ekey`
//! and checks that a few seconds of video decrypt to valid H.264. Frames are
//! counted and dropped unless `OPENPLAYD_PROBE_SHOW` names an ffplay binary, which
//! then shows them in a window. Nothing is saved and keys are never printed.
use crate::auth::fairplay::FairPlaySession;
use crate::control::native::label;
use crate::transport::native::write_by;
use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use cidermill_airplay::{
    cipher::EncryptedTransport,
    mirror::{
        HEADER_LEN, MirrorEvent, MirrorKey, MirrorStreamReader, PacketHeader, PayloadKind,
        StreamKey,
        avc::{AvcConfig, START_CODE, split_avcc},
        setup::integer,
    },
    pairing::SessionKeys,
};
use std::{
    io::{self, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    process::{Child, Command, Stdio},
    thread,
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
    let unwraps = if fairplay() { 1 << 14 } else { 0 };
    base | extra | unwraps
}

pub fn note(text: &str) {
    eprintln!("probe: {text}");
}

fn fairplay() -> bool {
    std::env::var_os("OPENPLAYD_PROBE_FAIRPLAY").is_some()
}

fn describe_setup(dict: &plist::Dictionary) {
    for key in ["ekey", "eiv", "isScreenMirroringSession", "timingPort"] {
        let present = if dict.contains_key(key) {
            "present"
        } else {
            "absent"
        };
        note(&format!("session SETUP {key}: {present}"));
    }
    let timing = match dict.get("timingProtocol").and_then(|v| v.as_string()) {
        Some("NTP") => "NTP",
        Some("PTP") => "PTP",
        Some("None") => "None",
        Some(_) => "other",
        None => "absent",
    };
    note(&format!("session SETUP timingProtocol: {timing}"));
}

/// Asks the sender for its clock every two seconds, as a mirroring receiver does.
fn ask_time(socket: UdpSocket, sender: SocketAddr, end: Instant) {
    let start = Instant::now();
    let mut heard = false;
    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
    while Instant::now() < end {
        let mut packet = [0; 32];
        packet[..4].copy_from_slice(&[0x80, 0xd2, 0x00, 0x07]);
        let at = start.elapsed();
        let fraction = (u64::from(at.subsec_nanos()) << 32) / 1_000_000_000;
        packet[24..].copy_from_slice(&(((at.as_secs() + 1) << 32) | fraction).to_be_bytes());
        if socket.send_to(&packet, sender).is_err() {
            return;
        }
        let mut answer = [0; 128];
        if socket.recv_from(&mut answer).is_ok() && !heard {
            heard = true;
            note("timing: the sender answers");
        }
        thread::sleep(Duration::from_secs(2).min(end.saturating_duration_since(Instant::now())));
    }
}

/// Video keyed from the pairing alone, for a session `SETUP` without `ekey`.
/// Each frame is ChaCha20-Poly1305 with its header as associated data and the
/// frame count as nonce, so opening one proves the key and the framing.
pub struct PairedVideo {
    ciphers: Vec<ChaCha20Poly1305>,
    buffer: Vec<u8>,
    frames: u64,
}

pub enum Packet {
    Frame {
        idr: bool,
        nals: usize,
        annex_b: Vec<u8>,
    },
    Codec {
        bytes: usize,
        option: u16,
        annex_b: Vec<u8>,
    },
    Other,
}

impl PairedVideo {
    pub fn new(keys: &SessionKeys, id: u64) -> Option<Self> {
        // The id is written as decimal text. Which sign senders use is not yet
        // known, so the first frame picks. The two agree below 2^63.
        let mut ids = vec![id.to_string()];
        if id > i64::MAX as u64 {
            ids.push(id.cast_signed().to_string());
        }
        let ciphers = ids
            .iter()
            .map(|id| {
                let salt = format!("DataStream-Salt{id}");
                let info = b"DataStream-Output-Encryption-Key";
                SessionKeys::derive(&keys.shared_secret, salt.as_bytes(), info, info)
                    .map(|derived| ChaCha20Poly1305::new(&derived.write_key.into()))
            })
            .collect::<Result<_, _>>()
            .ok()?;
        Some(Self {
            ciphers,
            buffer: Vec::new(),
            frames: 0,
        })
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next whole packet, `Ok(None)` if more bytes are needed.
    pub fn next_packet(&mut self) -> Result<Option<Packet>, &'static str> {
        if self.buffer.len() < HEADER_LEN {
            return Ok(None);
        }
        let header = PacketHeader::decode(&self.buffer).map_err(|_| "bad header")?;
        let length = header.payload_len as usize;
        if length > 4 * 1024 * 1024 {
            return Err("packet over 4 MiB");
        }
        if self.buffer.len() < HEADER_LEN + length {
            return Ok(None);
        }
        let packet: Vec<u8> = self.buffer.drain(..HEADER_LEN + length).collect();
        let (aad, msg) = packet.split_at(HEADER_LEN);
        Ok(Some(match header.kind {
            PayloadKind::Video => {
                let mut nonce = [0; 12];
                nonce[4..].copy_from_slice(&self.frames.to_le_bytes());
                let nonce = Nonce::from(nonce);
                let (at, plain) = self
                    .ciphers
                    .iter()
                    .enumerate()
                    .find_map(|(i, c)| Some((i, c.decrypt(&nonce, Payload { msg, aad }).ok()?)))
                    .ok_or("frame did not authenticate")?;
                self.ciphers = vec![self.ciphers.swap_remove(at)];
                self.frames += 1;
                let nals = split_avcc(&plain).map_err(|_| "decrypted, but not whole NAL units")?;
                let mut annex_b = Vec::with_capacity(plain.len());
                for nal in &nals {
                    annex_b.extend_from_slice(&START_CODE);
                    annex_b.extend_from_slice(nal);
                }
                Packet::Frame {
                    idr: header.is_idr(),
                    nals: nals.len(),
                    annex_b,
                }
            }
            PayloadKind::CodecConfig => Packet::Codec {
                bytes: length,
                option: header.option,
                annex_b: AvcConfig::parse(msg)
                    .map_err(|_| "codec record is not H.264")?
                    .annex_b(),
            },
            _ => Packet::Other,
        }))
    }
}

fn accept_by(listener: &TcpListener, end: Instant) -> io::Result<TcpStream> {
    listener.set_nonblocking(true)?;
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < end => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e),
        }
    };
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    note("video: the sender connected");
    Ok(socket)
}

/// A local ffplay window fed over a pipe. Closing the window ends only the picture.
struct Window(Child);

impl Window {
    fn open() -> Option<Self> {
        let player = std::env::var_os("OPENPLAYD_PROBE_SHOW")?;
        // Raw H.264 has no timestamps, and without them ffplay shows nothing. A
        // rate above the sender's makes it draw each frame as soon as it arrives.
        let args = "-hide_banner -loglevel error -flags low_delay -probesize 32 \
                    -analyzeduration 0 -framerate 60 -sync video -vf setpts=N/60/TB \
                    -x 960 -y 540 -window_title openplayd -f h264 -i -";
        let child = Command::new(player)
            .args(args.split_whitespace())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn();
        note(if child.is_ok() {
            "window: opened"
        } else {
            "window: could NOT start the player"
        });
        child.ok().map(Self)
    }

    fn write(&mut self, bytes: &[u8]) -> bool {
        self.0
            .stdin
            .as_mut()
            .is_some_and(|pipe| pipe.write_all(bytes).is_ok())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn show(window: &mut Option<Window>, bytes: &[u8]) {
    if window.as_mut().is_some_and(|w| !w.write(bytes)) {
        note("window: closed");
        *window = None;
    }
}

/// How long one connection may last. A window needs longer than a check.
fn seconds() -> u64 {
    std::env::var("OPENPLAYD_PROBE_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(if fairplay() { 25 } else { 60 })
        .min(3600)
}

/// Like [`watch`], for a stream keyed from the pairing.
fn watch_paired(listener: &TcpListener, mut video: PairedVideo, end: Instant) {
    let (mut frames, mut idrs, mut units, mut codecs, mut others) =
        (0u64, 0u64, 0usize, 0u64, 0u64);
    let mut run = || -> io::Result<&'static str> {
        let mut socket = accept_by(listener, end)?;
        let mut window = Window::open();
        let mut chunk = vec![0; LIMIT];
        while Instant::now() < end {
            let count = socket.read(&mut chunk)?;
            if count == 0 {
                return Ok("the sender closed the stream");
            }
            video.push(&chunk[..count]);
            loop {
                match video.next_packet() {
                    Ok(None) => break,
                    Ok(Some(Packet::Frame { idr, nals, annex_b })) => {
                        show(&mut window, &annex_b);
                        if frames == 0 {
                            note("video: FIRST FRAME authenticated and split into NAL units");
                        }
                        frames += 1;
                        idrs += u64::from(idr);
                        units += nals;
                    }
                    Ok(Some(Packet::Codec {
                        bytes,
                        option,
                        annex_b,
                    })) => {
                        show(&mut window, &annex_b);
                        codecs += 1;
                        note(&format!(
                            "video: codec record, {bytes} bytes, option {option:#06x}"
                        ));
                    }
                    Ok(Some(Packet::Other)) => others += 1,
                    Err(why) => {
                        note(&format!("video: REJECTED after {frames} frames, {why}"));
                        return Ok("stopped on a rejected packet");
                    }
                }
            }
        }
        Ok("test time is up")
    };
    let result = run().unwrap_or("connection ended or timed out");
    note(&format!("video: {result}"));
    note(&format!(
        "video: {frames} frames, {idrs} IDR, {units} NAL units, {codecs} codec records, {others} other"
    ));
}

/// Reads the video connection and reports only sizes and counts. A wrong key is
/// caught because every decrypted payload must split into whole NAL units.
fn watch(listener: &TcpListener, key: &StreamKey, end: Instant) {
    let mut reader = MirrorStreamReader::new(key);
    if read_video(listener, &mut reader, end).is_err() {
        note("video: connection ended or timed out");
    }
    note(&format!("video: {:?}", reader.stats()));
}

fn read_video(
    listener: &TcpListener,
    reader: &mut MirrorStreamReader,
    end: Instant,
) -> io::Result<()> {
    let start = Instant::now();
    let mut socket = accept_by(listener, end)?;
    let mut chunk = vec![0; LIMIT];
    let mut first = true;
    while Instant::now() < end {
        let count = socket.read(&mut chunk)?;
        if count == 0 {
            note("video: the sender closed the stream");
            break;
        }
        if reader.feed(&chunk[..count], start.elapsed()).is_err() {
            note("video: REJECTED, bad format, over a limit or wrong key");
            break;
        }
        while let Some(event) = reader.poll_event() {
            match event {
                MirrorEvent::CodecConfig { sps, .. } => {
                    note(&format!("video: codec record {sps:?}"));
                }
                MirrorEvent::Frame { .. } if first => {
                    first = false;
                    note("video: FIRST FRAME decrypted to valid H.264");
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn typed(cseq: &str, media: &str, body: &[u8]) -> Vec<u8> {
    let mut wire = format!(
        "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nContent-Type: {media}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    wire.extend_from_slice(body);
    wire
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
    keys: &SessionKeys,
    info: &[u8],
) -> io::Result<()> {
    note("PAIRED: the sender verified and switched to encryption");
    let end = Instant::now() + Duration::from_secs(seconds());
    let local: IpAddr = socket.local_addr()?.ip();
    // Held open so the ports in the session reply stay reachable.
    let events = TcpListener::bind((local, 0))?;
    let timing = UdpSocket::bind((local, 0))?;
    let mut unwrap = FairPlaySession::new();
    let mut base: Option<MirrorKey> = None;
    let mut held: Vec<UdpSocket> = Vec::new();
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
            } else if fairplay() && name.starts_with("POST /fp-setup ") {
                let answer = if body.len() == 16 {
                    unwrap.setup(&body).map(|r| r.to_vec())
                } else {
                    unwrap.handshake(&body).map(|r| r.to_vec())
                };
                if let Ok(out) = answer {
                    note("FairPlay: step answered");
                    typed(&cseq, "application/octet-stream", &out)
                } else {
                    note("FairPlay: step REFUSED");
                    done = true;
                    reply(&cseq, "400 Bad Request", b"")
                }
            } else if name.starts_with("SETUP ") {
                let Ok(plist::Value::Dictionary(dict)) =
                    plist::Value::from_reader(io::Cursor::new(&body))
                else {
                    note("SETUP body is not a plist dictionary");
                    return Ok(());
                };
                let mut out = plist::Dictionary::new();
                if let Some(streams) = dict.get("streams").and_then(|v| v.as_array()) {
                    let mut answers = Vec::new();
                    for stream in streams.iter().take(8).filter_map(|s| s.as_dictionary()) {
                        let kind = stream.get("type").and_then(integer).unwrap_or(0);
                        note(&format!("stream SETUP type {kind}"));
                        let mut entry = plist::Dictionary::new();
                        entry.insert("type".into(), kind.into());
                        let id = stream.get("streamConnectionID").and_then(integer);
                        for key in ["shk", "shiv", "latencyMs", "supportsDynamicStreamID"] {
                            if stream.contains_key(key) {
                                note(&format!("stream SETUP {key}: present"));
                            }
                        }
                        let paired = id.and_then(|id| PairedVideo::new(keys, id));
                        if let (110, Some(id), Some(paired)) = (kind, id, paired) {
                            let video = TcpListener::bind((local, 0))?;
                            entry.insert("dataPort".into(), video.local_addr()?.port().into());
                            let stop = end - Duration::from_secs(5);
                            if let Some(base) = &base {
                                let key = base.stream(id);
                                thread::spawn(move || watch(&video, &key, stop));
                            } else {
                                note("no ekey, so trying the key from the pairing");
                                thread::spawn(move || watch_paired(&video, paired, stop));
                            }
                        } else if kind == 96 {
                            // Accepted and ignored, so audio cannot stop the video test.
                            for port in ["dataPort", "controlPort"] {
                                let audio = UdpSocket::bind((local, 0))?;
                                entry.insert(port.into(), audio.local_addr()?.port().into());
                                held.push(audio);
                            }
                        } else {
                            note("stream type not handled, or no key for it");
                            done = true;
                        }
                        answers.push(entry.into());
                    }
                    out.insert("streams".into(), plist::Value::Array(answers));
                } else {
                    describe_setup(&dict);
                    if let Some(wrapped) = dict.get("ekey").and_then(|v| v.as_data()) {
                        base = unwrap
                            .decrypt(wrapped)
                            .ok()
                            .map(|key| MirrorKey::from_session_key(&key, &keys.shared_secret));
                        note(if base.is_some() {
                            "FairPlay: ekey accepted, not yet proven right"
                        } else {
                            "FairPlay: ekey NOT unwrapped"
                        });
                    }
                    let port = dict.get("timingPort").and_then(integer);
                    if let Some(port) = port.and_then(|p| u16::try_from(p).ok()) {
                        let sender = SocketAddr::new(socket.peer_addr()?.ip(), port);
                        let clock = timing.try_clone()?;
                        thread::spawn(move || ask_time(clock, sender, end));
                    }
                    out.insert("eventPort".into(), events.local_addr()?.port().into());
                    out.insert("timingPort".into(), timing.local_addr()?.port().into());
                }
                if done {
                    reply(&cseq, "501 Not Implemented", b"")
                } else {
                    let mut wire = Vec::new();
                    plist::Value::Dictionary(out)
                        .to_writer_binary(&mut wire)
                        .map_err(|_| io::ErrorKind::InvalidData)?;
                    reply(&cseq, "200 OK", &wire)
                }
            } else if name.starts_with("GET_PARAMETER ") {
                typed(&cseq, "text/parameters", b"volume: 0.0\r\n")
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

#[cfg(test)]
mod tests {
    use super::*;

    // Two packets sealed by AirMirror's Python sender (MIT) from a synthetic
    // secret, bytes 0..32, with stream id 1234567890.
    const IDR: &str = "18000000001000000700000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000007669eed9f2a16623a3e584992bad1e3abad27f46ff0f21cf";
    const DELTA: &str = "1c00000000000000080000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000a849abdc1d13fadf47d6dd3180030ce50dbd7bc135a403971278bc23";

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn video(id: u64) -> PairedVideo {
        let secret: Vec<u8> = (0..32).collect();
        let keys = SessionKeys::derive(&secret, b"s", b"w", b"r").unwrap();
        PairedVideo::new(&keys, id).unwrap()
    }

    #[test]
    fn opens_frames_sealed_by_an_independent_sender() {
        let mut video = video(1_234_567_890);
        let wire = [unhex(IDR), unhex(DELTA)].concat();
        let mut seen = Vec::new();
        for byte in wire {
            video.push(&[byte]);
            if let Some(Packet::Frame { idr, nals, .. }) = video.next_packet().unwrap() {
                seen.push((idr, nals));
            }
        }
        assert_eq!(seen, [(true, 1), (false, 2)]);
    }

    #[test]
    fn refuses_a_wrong_key_a_changed_header_and_a_skipped_frame() {
        let mut changed = unhex(IDR);
        changed[9] ^= 1;
        for (id, wire) in [
            (1, unhex(IDR)),
            (1_234_567_890, changed),
            (1_234_567_890, unhex(DELTA)),
        ] {
            let mut video = video(id);
            video.push(&wire);
            assert!(video.next_packet().is_err());
        }
    }

    // Manual: rebuild H.264 from packets another sender sealed, for a decoder.
    #[test]
    #[ignore = "needs OPENPLAYD_VIDEO_IN and OPENPLAYD_VIDEO_OUT"]
    fn rebuilds_a_decodable_stream() {
        let wire = std::fs::read(std::env::var("OPENPLAYD_VIDEO_IN").unwrap()).unwrap();
        let mut video = video(1_234_567_890);
        let mut out = Vec::new();
        for part in wire.chunks(1448) {
            video.push(part);
            while let Some(packet) = video.next_packet().unwrap() {
                match packet {
                    Packet::Frame { annex_b, .. } | Packet::Codec { annex_b, .. } => {
                        out.extend(annex_b);
                    }
                    Packet::Other => {}
                }
            }
        }
        std::fs::write(std::env::var("OPENPLAYD_VIDEO_OUT").unwrap(), out).unwrap();
    }
}
