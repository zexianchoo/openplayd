//! Only entered on the verified connection. Polling on the control thread keeps
//! packet admission, pause, flush and teardown ordered without a command queue.
use super::{Alac, FORMAT, Output, Parameter, Reply, playout::Playout};
use crate::{
    control::native::{MediaType, Request, Response, Route, Status},
    media::{VirtualClock, sealed_audio::SealedAudio},
    mirror::{Timing, encode, plist::dictionary, ports},
    output::{gain, routing::Sync as MusicSync},
    session::{
        SessionId,
        ownership::{OutputGate, OutputLease, Route as MediaRoute},
    },
};
use cidermill_airplay::audio::StreamType;
use plist::{Dictionary, Value};
use std::{
    io,
    net::{IpAddr, TcpListener, TcpStream, UdpSocket},
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(30);
const TYPE: u64 = StreamType::REALTIME_CODE;

pub(crate) struct Stage {
    output: Output,
}

impl Stage {
    pub fn new(output: Output) -> io::Result<Self> {
        Alac::new()?;
        (output.check)()?;
        Ok(Self { output })
    }
}

struct Claim(OutputLease, Instant);
impl Claim {
    fn is_current(&self) -> bool {
        Instant::now() < self.1 && self.0.is_current()
    }
}

struct Transport {
    _events: TcpListener,
    _timing: Timing,
}

struct Stream<'a> {
    peer: IpAddr,
    sockets: [UdpSocket; 2],
    sealed: SealedAudio,
    audio: Playout<'a>,
    // Release only after the output and sockets have stopped.
    claim: Claim,
}

pub(crate) struct Session<'a> {
    stage: &'a Stage,
    metrics: Option<crate::telemetry::Metrics>,
    gate: OutputGate,
    gain: gain::Settings,
    sync: MusicSync,
    clock: &'a VirtualClock,
    transport: Option<Transport>,
    stream: Option<Stream<'a>>,
    playing_since: Option<Duration>,
    activity: Duration,
}

impl<'a> Session<'a> {
    pub fn new(stage: &'a Stage, clock: &'a VirtualClock, gate: OutputGate) -> Self {
        Self {
            stage,
            metrics: None,
            gate,
            gain: gain::Settings::default(),
            sync: MusicSync::Off,
            clock,
            transport: None,
            stream: None,
            playing_since: None,
            activity: Duration::ZERO,
        }
    }

    pub fn with_metrics(mut self, metrics: Option<crate::telemetry::Metrics>) -> Self {
        self.metrics = metrics;
        self
    }

    /// Settings are copied into each newly authorized stream, never inherited
    /// from the previous owner or reset by a FLUSH.
    pub fn with_output(mut self, gain: gain::Settings, sync: MusicSync) -> Self {
        self.gain = gain;
        self.sync = sync;
        self
    }

    /// A standalone session starts with an NTP setup, not FairPlay or video.
    /// Once engaged, never fall through to another route on a malformed request.
    pub fn claims(&self, request: &Request) -> bool {
        self.transport.is_some()
            || request.route == Route::Options
            || request.route == Route::Setup
                && dictionary(&request.body).is_some_and(|d| {
                    d.contains_key("timingProtocol")
                        && d.get("isScreenMirroringSession")
                            .and_then(Value::as_boolean)
                            != Some(true)
                })
    }

    pub fn active(&self) -> bool {
        self.stream.is_some()
    }

    /// Advance only for time spent playing. A pause freezes reorder deadlines too.
    fn advance(&mut self, now: Duration) {
        if let Some(last) = &mut self.playing_since {
            self.clock.advance(now.saturating_sub(*last));
            *last = now;
        }
    }

    pub fn poll(&mut self, now: Duration) -> io::Result<()> {
        if self.transport.is_some() && now.saturating_sub(self.activity) >= IDLE {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.advance(now);
        let Some(stream) = &mut self.stream else {
            return Ok(());
        };
        if !stream.claim.is_current() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if stream.receive()? {
            self.activity = now;
        }
        if self.playing_since.is_some() {
            stream.audio.poll(|| stream.claim.is_current())?;
        }
        Ok(())
    }

    pub fn handle(
        &mut self,
        control: &TcpStream,
        request: &Request,
        now: Duration,
        owner: &SessionId,
        expires: Instant,
    ) -> Result<Response, Status> {
        if request.echo.http || self.stream.as_ref().is_some_and(|s| !s.claim.is_current()) {
            return Err(Status::BadRequest);
        }
        self.advance(now);
        match request.route {
            Route::Setup => {
                let dict = dictionary(&request.body).ok_or(Status::BadRequest)?;
                if dict.contains_key("ekey")
                    || dict
                        .get("isScreenMirroringSession")
                        .is_some_and(|v| v.as_boolean() != Some(false))
                {
                    return Err(Status::NotImplemented);
                }
                let response = match (&self.transport, dict.get("streams")) {
                    (None, None) => self.start_session(control, &dict)?,
                    (Some(_), Some(streams)) if self.stream.is_none() => {
                        self.start_stream(control, streams, owner, expires)?
                    }
                    _ => return Err(Status::BadRequest),
                };
                self.activity = now;
                return Ok(response);
            }
            Route::Options | Route::Feedback => (),
            Route::Teardown => {
                self.transport = None;
                self.stream = None;
                self.playing_since = None;
            }
            Route::Record if self.stream.is_some() => {
                self.playing_since = Some(now);
                self.activity = now;
            }
            Route::Pause if self.playing_since.is_some() => {
                self.playing_since = None;
                self.activity = now;
            }
            Route::Flush => {
                let (seq, stamp) = request
                    .rtp_info
                    .as_deref()
                    .and_then(boundary)
                    .ok_or(Status::BadRequest)?;
                let stream = self.stream.as_mut().ok_or(Status::BadRequest)?;
                stream
                    .audio
                    .flush(seq, stamp)
                    .map_err(|_| Status::Unavailable)?;
                self.activity = now;
            }
            Route::SetParameter | Route::GetParameter => {
                let stream = self.stream.as_mut().ok_or(Status::BadRequest)?;
                let order = request.echo.order().ok_or(Status::BadRequest)?;
                // Binary artwork and metadata must stay opaque, even when their
                // payload happens to begin with the name of a control.
                if request.body.starts_with(b"volume")
                    && request.parameter_type.as_deref().is_none_or(|mime| {
                        mime.eq_ignore_ascii_case("text/parameters")
                            || mime.eq_ignore_ascii_case("application/octet-stream")
                    })
                {
                    return Ok(gain::parameter(request, Some(&mut stream.audio.gain)));
                }
                let reply = stream.audio.sink.parameter(Parameter {
                    order,
                    write: request.route == Route::SetParameter,
                    body: &request.body,
                    content_type: request.parameter_type.as_deref(),
                    rtp_info: request.rtp_info.as_deref(),
                });
                return Ok(match reply {
                    Reply::Applied => Response::empty(Status::Ok),
                    Reply::Invalid => Response::empty(Status::BadRequest),
                    Reply::Unsupported => Response::empty(Status::NotImplemented),
                    Reply::Value(value) if value.len() <= 1024 => {
                        Response::with_body(Status::Ok, MediaType::Parameters, value)
                    }
                    Reply::Unavailable | Reply::Value(_) => Response::empty(Status::Unavailable),
                });
            }
            _ => return Err(Status::BadRequest),
        }
        Ok(Response::empty(Status::Ok))
    }

    fn start_session(
        &mut self,
        control: &TcpStream,
        dict: &Dictionary,
    ) -> Result<Response, Status> {
        if dict.get("timingProtocol").and_then(Value::as_string) != Some("NTP") {
            return Err(Status::NotImplemented);
        }
        let port = dict
            .get("timingPort")
            .and_then(Value::as_unsigned_integer)
            .and_then(|v| u16::try_from(v).ok())
            .filter(|v| *v != 0)
            .ok_or(Status::BadRequest)?;
        let mut local = control.local_addr().map_err(|_| Status::Unavailable)?;
        local.set_port(0);
        let events = TcpListener::bind(local).map_err(|_| Status::Unavailable)?;
        let timing = Timing::start(control, port).map_err(|_| Status::Unavailable)?;
        let mut reply = Dictionary::new();
        reply.insert(
            "eventPort".into(),
            events
                .local_addr()
                .map_err(|_| Status::Unavailable)?
                .port()
                .into(),
        );
        reply.insert("timingPort".into(), timing.port().into());
        self.transport = Some(Transport {
            _events: events,
            _timing: timing,
        });
        encode(reply)
    }

    fn start_stream(
        &mut self,
        control: &TcpStream,
        streams: &Value,
        owner: &SessionId,
        expires: Instant,
    ) -> Result<Response, Status> {
        let key = validate(streams)?;
        let lease = self
            .gate
            .claim(MediaRoute::Music, control, expires)
            .map_err(|_| Status::Unavailable)?;
        let claim = Claim(lease, expires);
        let open = || -> io::Result<_> {
            let mut local = control.local_addr()?;
            local.set_port(0);
            let sockets = [UdpSocket::bind(local)?, UdpSocket::bind(local)?];
            for socket in &sockets {
                socket.set_nonblocking(true)?;
            }
            let ports = ports(
                TYPE,
                &[
                    ("dataPort", sockets[0].local_addr()?.port()),
                    ("controlPort", sockets[1].local_addr()?.port()),
                ],
            );
            if !claim.is_current() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let stream = Stream {
                peer: control.peer_addr()?.ip(),
                sockets,
                sealed: SealedAudio::new(&[key]),
                audio: Playout::new(
                    self.clock,
                    (self.stage.output.open)(owner, expires)?,
                    self.gain,
                    self.sync,
                )?
                .with_metrics(self.metrics.as_ref()),
                claim,
            };
            Ok((stream, ports))
        };
        let (stream, ports) = open().map_err(|_| Status::Unavailable)?;
        self.stream = Some(stream);
        let mut reply = Dictionary::new();
        reply.insert("streams".into(), Value::Array(vec![ports]));
        encode(reply)
    }
}

impl Stream<'_> {
    /// Bound work even under continuous UDP input. A full datagram buffer avoids
    /// platform-dependent truncation. SealedAudio caps accepted packets at 2 KiB.
    fn receive(&mut self) -> io::Result<bool> {
        let mut accepted = false;
        let mut buffer = [0; 65536];
        for (index, socket) in self.sockets.iter().enumerate() {
            for _ in 0..8 {
                let n = match socket.recv_from(&mut buffer) {
                    Ok((n, from)) if from.ip() == self.peer => n,
                    Ok(_) => continue,
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) =>
                    {
                        break;
                    }
                    Err(e) => return Err(e),
                };
                let packet = &buffer[..n];
                let opened = if index == 0 {
                    self.sealed.open(packet)
                } else {
                    self.sealed.open_resent(packet)
                };
                if let Ok(frames) = opened {
                    for frame in frames {
                        accepted |= self.audio.push(frame.rtp());
                    }
                }
            }
        }
        Ok(accepted)
    }
}

fn validate(streams: &Value) -> Result<[u8; 32], Status> {
    let [stream] = streams.as_array().ok_or(Status::BadRequest)?.as_slice() else {
        return Err(Status::NotImplemented);
    };
    let entry = stream.as_dictionary().ok_or(Status::BadRequest)?;
    for (field, value) in [
        ("type", TYPE),
        ("ct", FORMAT.compression),
        ("audioFormat", FORMAT.audio_format),
        ("sr", FORMAT.sample_rate.into()),
        ("spf", FORMAT.frames_per_packet.into()),
    ] {
        if entry
            .get(field)
            .and_then(Value::as_unsigned_integer)
            .ok_or(Status::BadRequest)?
            != value
        {
            return Err(Status::NotImplemented);
        }
    }
    if entry.contains_key("streamConnections") || entry.contains_key("ekey") {
        return Err(Status::NotImplemented);
    }
    entry
        .get("shk")
        .and_then(Value::as_data)
        .and_then(|v| v.try_into().ok())
        .ok_or(Status::BadRequest)
}

fn boundary(info: &str) -> Option<(u16, u32)> {
    let (seq, time) = info.strip_prefix("seq=")?.split_once(";rtptime=")?;
    if !seq.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((seq.parse().ok()?, time.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Clock;
    use cidermill_airplay::audio::StreamSetup;

    #[test]
    fn only_a_single_explicit_stereo_alac_stream() {
        let setup = StreamSetup::new(StreamType::Realtime, FORMAT, 1234, [77; 32], 1);
        let entry = setup.stream_dictionary();
        let streams = |entry: Dictionary| Value::Array(vec![entry.into()]);
        assert_eq!(validate(&streams(entry.clone())).ok(), Some([77; 32]));
        for (field, value) in [
            ("type", 103_u64),
            ("type", 110),
            ("ct", 8),
            ("audioFormat", 1 << 19),
            ("sr", 48000),
            ("spf", 4096),
        ] {
            let mut other = entry.clone();
            other.insert(field.into(), value.into());
            assert!(matches!(
                validate(&streams(other)),
                Err(Status::NotImplemented)
            ));
        }
        let mut invalid = entry.clone();
        invalid.insert("shk".into(), Value::Data(vec![0; 31]));
        assert!(matches!(
            validate(&streams(invalid)),
            Err(Status::BadRequest)
        ));
        let mixed = Value::Array(vec![entry.clone().into(), entry.into()]);
        assert!(matches!(validate(&mixed), Err(Status::NotImplemented)));
    }

    #[test]
    fn flush_is_unambiguous() {
        assert_eq!(
            boundary("seq=65535;rtptime=4294967295"),
            Some((65535, u32::MAX))
        );
        for info in [
            "seq=65536;rtptime=1",
            "seq=1;rtptime=4294967296",
            "seq=1;rtptime=+2",
            "seq=0",
            "seq=1;rtptime=1;rtptime=2",
        ] {
            assert_eq!(boundary(info), None);
        }
    }

    #[test]
    fn pause_excludes_wall_time_and_idle_is_bounded() {
        let stage = Stage::new(Output {
            check: Box::new(|| Ok(())),
            open: Box::new(|_, _| panic!("unexpected output")),
        })
        .unwrap();
        let clock = VirtualClock::default();
        let mut session = Session::new(&stage, &clock, OutputGate::new(Default::default()));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let control = listener.accept().unwrap().0;
        let mut setup = Dictionary::new();
        setup.insert("timingProtocol".into(), "NTP".into());
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        setup.insert(
            "timingPort".into(),
            sender.local_addr().unwrap().port().into(),
        );
        session.start_session(&control, &setup).unwrap();
        session.playing_since = Some(Duration::ZERO);
        session.poll(Duration::from_millis(20)).unwrap();
        session.playing_since = None;
        session.poll(Duration::from_secs(9)).unwrap();
        assert_eq!(clock.now(), Duration::from_millis(20));
        session.playing_since = Some(Duration::from_secs(10));
        session.poll(Duration::from_millis(10001)).unwrap();
        assert_eq!(clock.now(), Duration::from_millis(21));
        assert_eq!(
            session.poll(IDLE).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        drop(peer);
    }
}
