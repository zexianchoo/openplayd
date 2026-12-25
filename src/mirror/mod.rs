//! Negotiates screen video on a connection that already holds a pairing grant.
//!
//! Video only: sound and the shared clock are not built. `--mirror` is the only
//! option that enables or advertises this. The order of steps was observed from a Mac: `/fp-setup` twice, session `SETUP`, `RECORD`,
//! then a stream `SETUP`.
mod plist;
mod stream;

use crate::{
    auth::fairplay,
    control::native::{MediaType, Request, Response, Route, Status},
    media::sealed::SealedVideo,
};
use ::plist::{Dictionary, Value};
use cidermill_airplay::pairing::SessionKeys;
use std::{
    io::{self, Write},
    net::{TcpListener, TcpStream},
};
use stream::{Timing, Video};

/// Receives Annex B H.264. A write must not block for long, because ending the
/// session waits for it. An error ends the session.
pub type Output = Box<dyn Write + Send>;
/// Opens the operator's chosen output, once per accepted stream.
pub type OpenOutput = Box<dyn Fn() -> io::Result<Output> + Send + Sync>;

const SCREEN: u64 = 110;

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
    video: Option<Video>,
}

/// One connection's mirror state. Dropping it stops and joins every worker.
pub struct Session<'a> {
    control: TcpStream,
    keys: SessionKeys,
    open: &'a OpenOutput,
    handshake: Handshake,
    active: Option<Active>,
}

impl<'a> Session<'a> {
    pub fn new(control: TcpStream, keys: SessionKeys, open: &'a OpenOutput) -> Self {
        Self {
            control,
            keys,
            open,
            handshake: Handshake::Setup,
            active: None,
        }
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
                    self.start_stream(&dict)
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
                let streams = plist::dictionary(body).is_some_and(|d| d.contains_key("streams"));
                match &mut self.active {
                    Some(active) if streams => active.video = None,
                    active => *active = None,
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
                video: None,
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

    fn start_stream(&mut self, dict: &Dictionary) -> Result<Response, Status> {
        let active = self.active.as_mut().ok_or(Status::BadRequest)?;
        let streams = dict.get("streams").and_then(Value::as_array);
        let [Value::Dictionary(stream)] = streams.ok_or(Status::BadRequest)?.as_slice() else {
            return Err(Status::NotImplemented);
        };
        if stream.get("type").and_then(Value::as_unsigned_integer) != Some(SCREEN) {
            return Err(Status::NotImplemented);
        }
        if active.video.is_some() {
            return Err(Status::BadRequest);
        }
        let id = match stream.get("streamConnectionID") {
            Some(Value::Integer(id)) => id
                .as_unsigned()
                .or_else(|| id.as_signed().map(i64::cast_unsigned)),
            _ => None,
        };
        let sealed = SealedVideo::new(&self.keys, id.ok_or(Status::BadRequest)?)
            .ok_or(Status::InternalError)?;
        let video = (self.open)()
            .and_then(|output| Video::start(&self.control, sealed, output))
            .map_err(|_| Status::Unavailable)?;
        let mut entry = Dictionary::new();
        entry.insert("type".into(), SCREEN.into());
        entry.insert("dataPort".into(), video.port().into());
        active.video = Some(video);
        let mut reply = Dictionary::new();
        reply.insert("streams".into(), Value::Array(vec![entry.into()]));
        encode(reply)
    }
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
