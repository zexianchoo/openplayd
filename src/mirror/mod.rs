//! Negotiates screen video and sound on a connection that already holds a
//! pairing grant.
//!
//! Sound waits for the picture from the same moment. `--mirror` is the only
//! option that enables or advertises this, and sound also needs `--sound`. The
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
};
use ::plist::{Dictionary, Value};
use cidermill_airplay::pairing::SessionKeys;
use sound::Sound;
use std::{
    io::{self, Write},
    net::{TcpListener, TcpStream},
};
use stream::{Timing, Video};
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
    handshake: Handshake,
    active: Option<Active>,
}

impl<'a> Session<'a> {
    pub fn new(control: TcpStream, keys: SessionKeys, outputs: &'a Outputs) -> Self {
        Self {
            control,
            keys,
            outputs,
            handshake: Handshake::Setup,
            active: None,
        }
    }

    /// Whether the sender has begun the handshake that only mirroring needs.
    #[cfg(feature = "direct")]
    pub fn is_engaged(&self) -> bool {
        self.handshake != Handshake::Setup
    }

    /// Any `Err` status must close the connection after it is sent.
    pub fn handle(&mut self, request: &Request) -> Result<Response, Status> {
        let body = &request.body;
        match request.route {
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
            Route::GetParameter if body.trim_ascii() == b"volume" => Ok(Response::with_body(
                Status::Ok,
                MediaType::Parameters,
                b"volume: 0.0\r\n".to_vec(),
            )),
            Route::Record | Route::GetParameter | Route::SetParameter | Route::Feedback => {
                Ok(Response::empty(Status::Ok))
            }
            Route::Teardown => {
                let dict = plist::dictionary(body).unwrap_or_default();
                match (&mut self.active, dict.get("streams")) {
                    (Some(active), Some(streams)) => active.stop(streams),
                    (active, _) => *active = None,
                }
                Ok(Response::empty(Status::Ok))
            }
            _ => Err(Status::NotImplemented),
        }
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
            let active = Active {
                _events: events,
                timing: Timing::start(&self.control, port)?,
                picture: Picture::new(),
                video: None,
                sound: None,
            };
            Ok((active, port_of_events))
        };
        let (active, events) = start().map_err(|_| Status::Unavailable)?;
        let mut reply = Dictionary::new();
        reply.insert("eventPort".into(), events.into());
        reply.insert("timingPort".into(), active.timing.port().into());
        self.active = Some(active);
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

        let video = screen
            .map(|sealed| {
                let output = (self.outputs.video)()?;
                Video::start(&self.control, sealed, output, active.picture.clone())
            })
            .transpose()
            .map_err(|_| Status::Unavailable)?;
        let sound = key
            .zip(self.outputs.sound.as_ref())
            .map(|(key, open)| Sound::start(&self.control, &key, open()?, active.picture.clone()))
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
    }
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

fn ports(kind: u64, ports: &[(&str, u16)]) -> Value {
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
    let mut display = Dictionary::new();
    for (key, value) in [
        ("widthPixels", 1920_u64),
        ("heightPixels", 1080),
        ("maxFPS", 30),
        ("features", 14),
    ] {
        display.insert(key.into(), value.into());
    }
    display.insert("uuid".into(), "e0ff8a27-6738-3d56-8a16-cc53aacee925".into());
    Value::Array(vec![display.into()])
}

fn encode(reply: Dictionary) -> Result<Response, Status> {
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
