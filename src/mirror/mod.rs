//! Negotiates screen video and sound on a connection that already holds a
//! pairing grant.
//!
//! By default sound follows the picture clock. Only `--mirror` advertises
//! mirroring and sound also needs `--sound` or `--null-sound`. The
//! order of steps was observed from a Mac: `/fp-setup` twice, session `SETUP`,
//! `RECORD`, then a stream `SETUP` for video and another for sound.
pub(crate) mod plist;
mod sound;
mod stream;
mod sync;

use crate::{
    auth::fairplay,
    control::native::{MediaType, Request, Response, Route, Status},
    media::sealed::{SealedVideo, stream_keys},
    output::video::{
        Profile,
        stats::session::{Meter, Observer},
    },
    output::{gain, routing},
    session::ownership::{OutputGate, OutputLease, Route as OutputRoute},
    telemetry::{MediaSession, Metrics},
};
use ::plist::{Dictionary, Value};
use cidermill_airplay::pairing::SessionKeys;
use sound::Sound;
use std::{
    io::{self, Write},
    net::{TcpListener, TcpStream},
};
pub(crate) use stream::Timing;
use stream::Video;
use sync::Picture;

/// Receives Annex B H.264, or the PCM of [`crate::media::eld`]. A write must not
/// block for long, because ending the session waits for it. An error ends the
/// session.
pub type Output = Box<dyn Write + Send>;
/// Opens the operator's chosen output, once per accepted stream.
pub type OpenOutput = Box<dyn Fn() -> io::Result<Output> + Send + Sync>;

/// The outputs the operator chose. Without `sound`, a request for it is refused.
pub struct Outputs {
    pub video: OpenOutput,
    pub sound: Option<OpenOutput>,
}

const SCREEN: u64 = 110;
const SOUND: u64 = 96;
/// AAC-ELD at 44.1 kHz in stereo, as doubletake and UxPlay name it.
const SOUND_FORMAT: [(&str, u64); 3] = [("ct", 8), ("spf", 480), ("audioFormat", 0x100_0000)];

#[derive(PartialEq, Eq)]
enum Handshake {
    Setup,
    Reply,
    Done,
}

/// Held only to keep the port in the session reply reachable.
struct Active {
    _events: TcpListener,
    timing: Timing,
    picture: Picture,
    video: Option<Video>,
    sound: Option<Sound>,
    media: Option<MediaSession>,
    // Last: acknowledge cancellation only after both workers have joined.
    lease: Option<OutputLease>,
}

/// One checked entry of a stream `SETUP`.
enum Stream {
    Screen(SealedVideo),
    /// The keys it may be sealed with.
    Sound(Vec<[u8; 32]>),
}

/// One connection's mirror state. Dropping it stops and joins every worker.
pub struct Session<'a> {
    control: TcpStream,
    keys: SessionKeys,
    outputs: &'a Outputs,
    gain: gain::Settings,
    routing: routing::Routing,
    #[cfg(unix)]
    exports: Option<&'a crate::export::Exports>,
    profile: Profile,
    observer: Observer,
    metrics: Option<Metrics>,
    handshake: Handshake,
    active: Option<Active>,
    admission: Option<(OutputGate, std::time::Instant)>,
}

impl<'a> Session<'a> {
    pub fn new(control: TcpStream, keys: SessionKeys, outputs: &'a Outputs) -> Self {
        Self {
            control,
            keys,
            outputs,
            gain: gain::Settings::default(),
            routing: routing::Routing::default(),
            #[cfg(unix)]
            exports: None,
            profile: Profile::MIRROR,
            observer: Default::default(),
            metrics: None,
            handshake: Handshake::Setup,
            active: None,
            admission: None,
        }
    }

    pub(crate) fn with_metrics(mut self, metrics: Option<Metrics>) -> Self {
        self.metrics = metrics;
        self
    }

    pub(crate) fn with_admission(
        mut self,
        gate: OutputGate,
        grant_deadline: std::time::Instant,
    ) -> Self {
        self.admission = Some((gate, grant_deadline));
        self
    }

    pub fn with_routing(mut self, routing: routing::Routing) -> Self {
        self.routing = routing;
        self
    }

    pub fn with_gain(mut self, gain: gain::Settings) -> Self {
        self.gain = gain;
        self
    }

    #[cfg(unix)]
    pub(crate) fn with_exports(mut self, exports: Option<&'a crate::export::Exports>) -> Self {
        self.exports = exports;
        self
    }

    pub(crate) fn with_profile(mut self, profile: Profile, observer: Observer) -> Self {
        self.observer = observer;
        self.profile = profile;
        self
    }

    /// Whether the sender has begun the handshake that only mirroring needs.
    pub fn is_engaged(&self) -> bool {
        self.handshake != Handshake::Setup
    }

    /// Any `Err` status must close the connection after it is sent.
    pub fn handle(&mut self, request: &Request) -> Result<Response, Status> {
        let body = &request.body;
        let response = match request.route {
            Route::FairPlaySetup => self.fairplay(body),
            Route::Setup if self.handshake != Handshake::Done => Err(Status::BadRequest),
            Route::Setup => {
                let dict = plist::dictionary(body).ok_or(Status::BadRequest)?;
                if dict.contains_key("streams") {
                    self.start_streams(&dict)
                } else {
                    self.start_session(&dict)
                }
            }
            _ if self.active.is_none() => Err(Status::BadRequest),
            Route::Feedback => {
                if let Some(video) = self.active.as_ref().and_then(|s| s.video.as_ref()) {
                    video.feedback(body);
                }
                Ok(Response::empty(Status::Ok))
            }
            Route::GetParameter | Route::SetParameter => {
                if self
                    .active
                    .as_ref()
                    .and_then(|a| a.lease.as_ref())
                    .is_some_and(|lease| !lease.is_current())
                {
                    return Ok(Response::empty(Status::Unavailable));
                }
                // A Mac queries the starting level before starting the stream.
                // Writes require a live sink. Parameter errors are nonterminal.
                if let Some(sound) = self.active.as_ref().and_then(|a| a.sound.as_ref()) {
                    Ok(sound.gain.handle(request))
                } else if request.route == Route::GetParameter && self.outputs.sound.is_some() {
                    Ok(gain::parameter(
                        request,
                        Some(&mut gain::Gain::new(self.gain)),
                    ))
                } else {
                    Ok(Response::empty(Status::Unavailable))
                }
            }
            Route::Record => Ok(Response::empty(Status::Ok)),
            Route::Teardown => {
                let dict = plist::dictionary(body).unwrap_or_default();
                match (&mut self.active, dict.get("streams")) {
                    (Some(active), Some(streams)) => active.stop(streams),
                    (active, _) => *active = None,
                }
                Ok(Response::empty(Status::Ok))
            }
            _ => Err(Status::NotImplemented),
        };
        #[cfg(unix)]
        if response.is_ok()
            && request.route != Route::Teardown
            && let Some((id, remote)) = &request.dacp
            && let Some((g, tap)) = self.active.as_ref().and_then(|a| a.picture.export.as_ref())
        {
            let _ = tap.control(*g, id, remote);
        }
        response
    }

    fn fairplay(&mut self, body: &[u8]) -> Result<Response, Status> {
        let next = match (&self.handshake, body.len()) {
            (Handshake::Setup, 16) => Handshake::Reply,
            (Handshake::Reply, 164) => Handshake::Done,
            _ => return Err(Status::BadRequest),
        };
        let reply = fairplay::answer(body).map_err(|_| Status::BadRequest)?;
        self.handshake = next;
        Ok(Response::with_body(
            Status::Ok,
            MediaType::OctetStream,
            reply,
        ))
    }

    fn start_session(&mut self, dict: &Dictionary) -> Result<Response, Status> {
        if self.active.is_some() {
            return Err(Status::BadRequest);
        }
        let screen = dict.get("isScreenMirroringSession");
        let clock = dict.get("timingProtocol").and_then(Value::as_string);
        // A wrapped key would need the PlayFair unwrap, which is not built in.
        if screen.and_then(Value::as_boolean) != Some(true)
            || clock != Some("NTP")
            || dict.contains_key("ekey")
        {
            return Err(Status::NotImplemented);
        }
        let port = dict
            .get("timingPort")
            .and_then(Value::as_unsigned_integer)
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port != 0)
            .ok_or(Status::BadRequest)?;
        let start = || -> io::Result<(Active, u16)> {
            let mut local = self.control.local_addr()?;
            local.set_port(0);
            let events = TcpListener::bind(local)?;
            let port_of_events = events.local_addr()?.port();
            let mut picture = Picture::new().with_clock(self.routing.mirror_clock());
            picture.metrics = self.metrics.clone();
            let active = Active {
                _events: events,
                timing: Timing::start(&self.control, port)?,
                picture,
                video: None,
                sound: None,
                media: None,
                lease: None,
            };
            Ok((active, port_of_events))
        };
        let (active, events) = start().map_err(|_| Status::Unavailable)?;
        let mut reply = Dictionary::new();
        reply.insert("eventPort".into(), events.into());
        reply.insert("timingPort".into(), active.timing.port().into());
        self.active = Some(active);
        #[cfg(unix)]
        if let (Some(active), Some(plan)) = (&mut self.active, self.exports)
            && plan.exports_control()
        {
            active.picture.attach(plan);
        }
        encode(reply)
    }

    /// Checks every entry before opening any output. If one output fails, the
    /// others opened here are closed again.
    fn start_streams(&mut self, dict: &Dictionary) -> Result<Response, Status> {
        let active = self.active.as_mut().ok_or(Status::BadRequest)?;
        let entries = dict.get("streams").and_then(Value::as_array);
        let entries = entries.ok_or(Status::BadRequest)?;
        if !(1..=2).contains(&entries.len()) {
            return Err(Status::NotImplemented);
        }
        let (mut screen, mut key) = (None, None);
        for entry in entries {
            let entry = entry.as_dictionary().ok_or(Status::BadRequest)?;
            if unsigned(entry, "type") == Some(SCREEN) {
                check_screen(entry, self.profile)?;
            }
            let taken = match check(entry, &self.keys, self.outputs)? {
                Stream::Screen(sealed) => {
                    screen.replace(sealed).is_some() || active.video.is_some()
                }
                Stream::Sound(keys) => key.replace(keys).is_some() || active.sound.is_some(),
            };
            if taken {
                return Err(Status::BadRequest);
            }
        }

        if let Some((gate, deadline)) = &self.admission {
            match &active.lease {
                Some(lease) if !lease.is_current() => return Err(Status::Unavailable),
                Some(_) => {}
                None => {
                    active.lease = Some(
                        gate.claim(OutputRoute::Mirror, &self.control, *deadline)
                            .map_err(|_| Status::Unavailable)?,
                    )
                }
            }
        }
        #[cfg(unix)]
        if active.video.is_none()
            && active.sound.is_none()
            && active.picture.export.is_none()
            && let Some(plan) = self.exports
        {
            active.picture.attach(plan);
        }
        let video = screen
            .map(|sealed| {
                let output = self.routing.video.open(&self.outputs.video)?;
                Video::start(
                    &self.control,
                    sealed,
                    output,
                    active.picture.clone(),
                    Meter::new(self.profile, self.observer.clone())
                        .with_metrics(self.metrics.clone()),
                )
            })
            .transpose()
            .map_err(|_| Status::Unavailable)?;
        let sound = key
            .zip(self.outputs.sound.as_ref())
            .map(|(key, open)| {
                Sound::start(
                    &self.control,
                    &key,
                    open()?,
                    active.picture.clone(),
                    self.gain,
                )
            })
            .transpose()
            .map_err(|_| Status::Unavailable)?;

        let mut replies = Vec::new();
        if let Some(video) = &video {
            replies.push(ports(SCREEN, &[("dataPort", video.port())]));
        }
        if let Some(sound) = &sound {
            let both = [
                ("dataPort", sound.data_port()),
                ("controlPort", sound.control_port()),
            ];
            replies.push(ports(SOUND, &both));
        }
        active.video = video.or(active.video.take());
        active.sound = sound.or(active.sound.take());
        if let Some(metrics) = &self.metrics {
            active
                .media
                .get_or_insert_with(|| metrics.media(OutputRoute::Mirror));
        }
        let mut reply = Dictionary::new();
        reply.insert("streams".into(), Value::Array(replies));
        encode(reply)
    }
}

impl Active {
    /// Stops the listed streams, or all of them if the list names none we know.
    fn stop(&mut self, streams: &Value) {
        let kinds: Vec<u64> = streams
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| unsigned(entry.as_dictionary()?, "type"))
            .collect();
        let all = !kinds.iter().any(|kind| [SCREEN, SOUND].contains(kind));
        if all || kinds.contains(&SCREEN) {
            self.video = None;
        }
        if all || kinds.contains(&SOUND) {
            self.sound = None;
        }
        if self.video.is_none() && self.sound.is_none() {
            #[cfg(unix)]
            {
                self.picture.export = None;
            }
            self.media = None;
            self.lease = None;
        }
    }
}

/// Some senders only name the stream type. Check explicit offers before
/// accepting either stream, without requiring extra keys from older senders.
fn check_screen(entry: &Dictionary, profile: Profile) -> Result<(), Status> {
    let target = profile.target();
    for key in ["videoCodec", "codec"] {
        if let Some(value) = entry.get(key) {
            match value.as_string() {
                Some("h264" | "avc1") => (),
                Some(_) => return Err(Status::NotImplemented),
                None => return Err(Status::BadRequest),
            }
        }
    }
    for (name, ceiling) in [
        ("widthPixels", u64::from(target.width)),
        ("heightPixels", u64::from(target.height)),
        ("maxFPS", u64::from(target.fps)),
    ] {
        if let Some(value) = entry.get(name) {
            let offered = value
                .as_unsigned_integer()
                .filter(|v| *v != 0)
                .ok_or(Status::BadRequest)?;
            if offered > ceiling {
                return Err(Status::NotImplemented);
            }
        }
    }
    Ok(())
}

fn stream_id(entry: &Dictionary) -> Option<u64> {
    let Value::Integer(id) = entry.get("streamConnectionID")? else {
        return None;
    };
    id.as_unsigned()
        .or_else(|| id.as_signed().map(i64::cast_unsigned))
}

fn unsigned(dict: &Dictionary, key: &str) -> Option<u64> {
    dict.get(key).and_then(Value::as_unsigned_integer)
}

/// Refuses a missing or malformed field with 400, and a well-formed request for
/// something this receiver cannot do with 501.
fn check(entry: &Dictionary, keys: &SessionKeys, outputs: &Outputs) -> Result<Stream, Status> {
    match unsigned(entry, "type") {
        Some(SCREEN) => SealedVideo::new(keys, stream_id(entry).ok_or(Status::BadRequest)?)
            .map(Stream::Screen)
            .ok_or(Status::InternalError),
        // The newer `streamConnections` layout needs a different reply.
        Some(SOUND) if outputs.sound.is_some() && !entry.contains_key("streamConnections") => {
            for (name, supported) in SOUND_FORMAT {
                if unsigned(entry, name).ok_or(Status::BadRequest)? != supported {
                    return Err(Status::NotImplemented);
                }
            }
            // A Mac sends no `shk`. doubletake's sender does.
            let Some(key) = entry.get("shk") else {
                return stream_keys(keys, stream_id(entry).ok_or(Status::BadRequest)?)
                    .map(Stream::Sound)
                    .ok_or(Status::InternalError);
            };
            key.as_data()
                .and_then(|key| key.try_into().ok())
                .map(|key| Stream::Sound(vec![key]))
                .ok_or(Status::BadRequest)
        }
        _ => Err(Status::NotImplemented),
    }
}

pub(crate) fn ports(kind: u64, ports: &[(&str, u16)]) -> Value {
    let mut entry = Dictionary::new();
    entry.insert("type".into(), kind.into());
    for (name, port) in ports {
        entry.insert((*name).into(), (*port).into());
    }
    entry.into()
}

/// The one screen that `/info` describes. Without it, a real Mac pairs and then
/// gives up before asking for video. These are the values that Mac accepted, and
/// the identifier is the one UxPlay sends.
pub fn displays() -> Value {
    display(Profile::MIRROR)
}

pub(crate) fn display(profile: Profile) -> Value {
    let target = profile.target();
    let mut display = Dictionary::new();
    for (key, value) in [
        ("widthPixels", u64::from(target.width)),
        ("heightPixels", u64::from(target.height)),
        ("maxFPS", u64::from(target.fps)),
        ("features", 14),
    ] {
        display.insert(key.into(), value.into());
    }
    // This field is the period of a display refresh in seconds, not the frame cap.
    display.insert(
        "refreshRate".into(),
        (1.0 / f64::from(profile.selected_hz())).into(),
    );
    display.insert("overscanned".into(), target.overscan.into());
    display.insert("uuid".into(), "e0ff8a27-6738-3d56-8a16-cc53aacee925".into());
    Value::Array(vec![display.into()])
}

pub(crate) fn encode(reply: Dictionary) -> Result<Response, Status> {
    let mut body = Vec::new();
    Value::Dictionary(reply)
        .to_writer_binary(&mut body)
        .map_err(|_| Status::InternalError)?;
    Ok(Response::with_body(
        Status::Ok,
        MediaType::BinaryPlist,
        body,
    ))
}
