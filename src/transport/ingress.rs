//! Explicit, one-publisher clear RTP mode. No sender-provided paths or codecs
//! reach the OS. The normal control listener never enters this state machine.
use super::{ChunkReader, SocketReader, TIMEOUT, h264::Depacketizer};
use crate::{
    auth::{Decision, Provider},
    control::{Frame, Method, Request},
    media::{Audio, AudioFrame, AudioSink, Clock, Config, RtpPacket},
    session::{Command, ConnectionId, Phase, Registry, Shutdown, State},
};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    task::Poll,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    L16,
    H264,
}

struct Local;
impl Provider for Local {
    fn poll(&mut self, _: Duration) -> Poll<Decision> {
        Poll::Ready(Decision::Granted {
            expires_at: Duration::from_secs(24 * 3600),
        })
    }
}
struct Close<'a>(&'a TcpStream);
impl Shutdown for Close<'_> {
    fn run(&mut self, phase: Phase) -> io::Result<()> {
        if phase == Phase::CancelReaders {
            let _ = self.0.shutdown(std::net::Shutdown::Read);
        }
        Ok(())
    }
}
struct Monotonic(Instant);
impl Clock for Monotonic {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}
struct Pcm<'a>(&'a mut dyn Write, bool);
impl AudioSink for Pcm<'_> {
    fn write(&mut self, frame: AudioFrame) {
        if !self.1 {
            self.1 = self.0.write_all(&frame.payload).is_err();
        }
    }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

// Accept one explicitly mapped, unencrypted track. Ignore descriptive fields.
fn track(sdp: &[u8], profile: Profile) -> Option<u8> {
    let text = std::str::from_utf8(sdp).ok()?;
    let mut tracks = text.lines().filter_map(|s| s.strip_prefix("m="));
    let mut fields = tracks.next()?.split_ascii_whitespace();
    let (kind, encoding) = match profile {
        Profile::L16 => ("audio", "L16/44100/2"),
        Profile::H264 => ("video", "H264/90000"),
    };
    if tracks.next().is_some() || fields.next()? != kind {
        return None;
    }
    fields.next()?.parse::<u16>().ok()?;
    if fields.next()? != "RTP/AVP" {
        return None;
    }
    let id = fields.next()?.parse::<u8>().ok()?;
    if fields.next().is_some()
        || !(96..=127).contains(&id) && !(id == 10 && profile == Profile::L16)
    {
        return None;
    }
    let mut mapped = false;
    for line in text.lines() {
        if line.starts_with("k=")
            || line.starts_with("a=crypto:")
            || line.starts_with("a=rsaaeskey:")
            || line.starts_with("a=aesiv:")
        {
            return None;
        }
        if let Some(value) = line.strip_prefix("a=rtpmap:") {
            if mapped || !value.eq_ignore_ascii_case(&format!("{id} {encoding}")) {
                return None;
            }
            mapped = true;
        }
    }
    (mapped || id == 10).then_some(id)
}

fn rtp<'a>(bytes: &'a [u8], id: u8, source: &mut Option<u32>) -> io::Result<RtpPacket<'a>> {
    if bytes.len() < 12 || bytes[0] >> 6 != 2 || bytes[1] & 127 != id {
        return Err(invalid());
    }
    let mut fields = crate::wire::Reader::new(&bytes[2..]);
    let sequence = fields.read_u16_be().map_err(|_| invalid())?;
    let timestamp = fields.read_u32_be().map_err(|_| invalid())?;
    let ssrc = fields.read_u32_be().map_err(|_| invalid())?;
    if *source.get_or_insert(ssrc) != ssrc {
        return Err(invalid());
    }
    let mut offset = 12 + usize::from(bytes[0] & 15) * 4;
    if bytes[0] & 16 != 0 {
        let ext = bytes.get(offset..offset + 4).ok_or_else(invalid)?;
        offset += 4 + 4 * usize::from(u16::from_be_bytes([ext[2], ext[3]]));
    }
    let mut payload = bytes.get(offset..).ok_or_else(invalid)?;
    if bytes[0] & 32 != 0 {
        let count = usize::from(*payload.last().ok_or_else(invalid)?);
        if count == 0 || count >= payload.len() {
            return Err(invalid());
        }
        payload = &payload[..payload.len() - count];
    }
    if payload.is_empty() {
        return Err(invalid());
    }
    Ok(RtpPacket {
        sequence,
        timestamp,
        payload,
    })
}

struct Stream<'a> {
    track: Option<u8>,
    source: Option<u32>,
    profile: Profile,
    audio: Option<Audio<'a, Pcm<'a>>>,
    video: Depacketizer,
    writer: Option<&'a mut dyn Write>,
}
impl Stream<'_> {
    fn packet(&mut self, bytes: &[u8]) -> io::Result<()> {
        let packet = rtp(bytes, self.track.ok_or_else(invalid)?, &mut self.source)?;
        if let Some(audio) = self.audio.as_mut() {
            if !packet.payload.len().is_multiple_of(4) {
                return Err(invalid());
            }
            audio
                .push(audio.generation(), packet)
                .map_err(|_| invalid())?;
            if audio.sink().1 {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        } else {
            let mut out = self.writer.as_deref_mut().ok_or_else(invalid)?;
            self.video
                .push(packet.sequence, packet.timestamp, packet.payload, &mut out)?;
        }
        Ok(())
    }
}

/// Receive one clear stream over interleaved RTSP on an explicit loopback socket.
pub fn receive(socket: TcpStream, profile: Profile, output: &mut dyn Write) -> io::Result<()> {
    if !socket.local_addr()?.ip().is_loopback() || !socket.peer_addr()?.ip().is_loopback() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    socket.set_write_timeout(Some(TIMEOUT))?;
    let clock = Monotonic(Instant::now());
    let mut sessions = Registry::new(1, TIMEOUT);
    let id = sessions
        .connect(ConnectionId(0), Local, Close(&socket))
        .map_err(|_| invalid())?;
    let mut input = BufReader::new(SocketReader {
        socket: &socket,
        start: clock.0,
    });
    let mut reply = &socket;
    let mut frame = Frame::default();
    let mut stream = Stream {
        track: None,
        source: None,
        profile,
        audio: None,
        video: Depacketizer::default(),
        writer: Some(output),
    };
    let mut packet = Vec::new();
    let mut setup = false;
    let session_id = std::hash::RandomState::new();
    use std::hash::BuildHasher;
    let name = format!("{:016x}", session_id.hash_one(socket.peer_addr()?));
    loop {
        input.get_mut().begin_frame();
        let Some(&first) = input.fill_buf()?.first() else {
            break;
        };
        sessions.advance_to(clock.now()).map_err(|_| invalid())?;
        let state = sessions.state(&id).ok_or_else(invalid)?;
        if first == b'$' {
            if state != State::Streaming {
                return Err(invalid());
            }
            let mut h = [0; 4];
            input.read_exact(&mut h)?;
            let size = usize::from(u16::from_be_bytes([h[2], h[3]]));
            if size == 0 || h[1] > 1 {
                return Err(invalid());
            }
            packet.resize(size, 0);
            input.read_exact(&mut packet)?;
            if h[1] == 0 {
                stream.packet(&packet)?;
            }
            continue;
        }
        let bytes = frame.read(&mut input)?.ok_or_else(invalid)?;
        let Ok(request) = Request::parse_ingress(bytes) else {
            super::Response::BadRequest.write_to(&mut reply)?;
            return Err(invalid());
        };
        let mut extra = String::new();
        let status = match request.method {
            Method::Options => {
                extra.push_str("Public: OPTIONS, ANNOUNCE, SETUP, RECORD, TEARDOWN\r\n");
                "200 OK"
            }
            Method::Other("ANNOUNCE")
                if state == State::Connected && request.content_type == Some("application/sdp") =>
            {
                let mut body = vec![0; request.length];
                input.read_exact(&mut body)?;
                stream.track = track(&body, stream.profile);
                if stream.track.is_none() {
                    "415 Unsupported Media Type"
                } else {
                    sessions
                        .step(&id, Command::Authorize)
                        .map_err(|_| invalid())?;
                    sessions.advance_to(clock.now()).map_err(|_| invalid())?;
                    if sessions.state(&id) != Some(State::Ready) {
                        return Err(invalid());
                    }
                    "200 OK"
                }
            }
            Method::Other("SETUP") if state == State::Ready && !setup => {
                let mut parts = request
                    .transport
                    .unwrap_or_default()
                    .split(';')
                    .map(str::trim);
                if parts.next() != Some("RTP/AVP/TCP") || !parts.any(|v| v == "interleaved=0-1") {
                    "461 Unsupported Transport"
                } else {
                    setup = true;
                    extra
                        .push_str("Transport: RTP/AVP/TCP;unicast;interleaved=0-1;mode=record\r\n");
                    "200 OK"
                }
            }
            _ if setup && request.session != Some(&name) => "454 Session Not Found",
            Method::Other("RECORD") if setup && state == State::Ready => {
                sessions.step(&id, Command::Start).map_err(|_| invalid())?;
                if profile == Profile::L16 {
                    let sink = Pcm(stream.writer.take().ok_or_else(invalid)?, false);
                    stream.audio = Some(
                        Audio::new(
                            &clock,
                            sink,
                            Config {
                                clock_rate: 44100,
                                max_packets: 64,
                                max_bytes: 256 * 1024,
                                max_wait: Duration::from_millis(40),
                            },
                        )
                        .map_err(|_| invalid())?,
                    );
                }
                "200 OK"
            }
            Method::Other("TEARDOWN") if setup => "200 OK",
            _ => "455 Method Not Valid in This State",
        };
        if setup {
            extra.push_str(&format!("Session: {name}\r\n"));
        }
        write!(
            reply,
            "RTSP/1.0 {status}\r\nCSeq: {}\r\n{extra}Content-Length: 0\r\n\r\n",
            request.seq
        )?;
        if status != "200 OK" {
            return Err(invalid());
        }
        if request.method == Method::Other("TEARDOWN") {
            break;
        }
    }
    sessions.step(&id, Command::Eof).map_err(|_| invalid())?;
    if !setup {
        return Err(invalid());
    }
    Ok(())
}
