//! The requests that control a video, who may make them, and the playlists that
//! only the sender can read.
//!
//! One sender owns the player at a time. Its other connections may control the
//! video too, but only the connection that started it ends it by closing.
//!
//! Request and event shapes were learned from UxPlay
//! 026f9ba0a59d41002958e32f594c50d4be12c687, `lib/http_handlers.h` and
//! `lib/fcup_request.h` (LGPL-2.1-or-later, Copyright (c) 2024 fduncanh), and from
//! cidermill-airplay 0.10.0 (GPL-3.0-or-later), `client.rs`. Rewritten on
//! 2026-12-26.
use super::{
    Outputs,
    player::{Ask, Item, Phase, Player, Refusal, Start, Status as Playing},
    target::{Scheme, Target},
};
use crate::{
    control::native::{MediaType, Request, Response, Route, Status},
    mirror::plist::dictionary,
    output::{
        gain, routing,
        video::{Profile, stats::session::Observer},
    },
    session::ownership::{OutputGate, OutputLease, Ownership, Route as OutputRoute},
};
use plist::{Dictionary, Value};
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr, TcpListener},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who started the current video.
struct Owner {
    gain: gain::Control,
    lease: OutputLease,
    controller: Vec<u8>,
    session: Option<String>,
    connection: u64,
    /// The sender's name for the video.
    item: Option<String>,
}

/// The one player of a receiver, and who controls it.
pub struct Stage {
    outputs: Arc<Outputs>,
    player: Player,
    hls: super::Hls,
    profile: Option<Profile>,
    probing: Mutex<()>,
    /// Held while a command is applied, so commands cannot overtake each other.
    owner: Mutex<Option<Owner>>,
    desk: Arc<Desk>,
    connections: AtomicU64,
}

impl Stage {
    pub fn new(
        outputs: Outputs,
        hls: super::Hls,
        profile: Option<Profile>,
        observer: Observer,
    ) -> Self {
        let outputs = Arc::new(outputs);
        Self {
            player: Player::new(outputs.clone(), hls.clone(), profile, observer),
            profile,
            hls,
            probing: Mutex::new(()),
            outputs,
            owner: Mutex::default(),
            desk: Arc::default(),
            connections: AtomicU64::new(0),
        }
    }

    pub fn has_sound(&self) -> bool {
        self.outputs.sound.is_some()
    }

    /// `controller` is the identifier that the sender proved.
    pub fn join(
        &self,
        controller: Vec<u8>,
        peer: SocketAddr,
        local: SocketAddr,
        gate: OutputGate,
        control: std::net::TcpStream,
        grant_deadline: Instant,
    ) -> Session<'_> {
        Session {
            stage: self,
            metrics: None,
            gain: Default::default(),
            video: Default::default(),
            gate,
            control,
            grant_deadline,
            controller,
            connection: self.connections.fetch_add(1, Ordering::Relaxed),
            peer: peer.ip(),
            local,
            events: None,
            outbox: None,
        }
    }
}

/// A connection that takes requests for playlists.
struct Line {
    connection: u64,
    controller: Vec<u8>,
    session: Option<String>,
    outbox: mpsc::Sender<Vec<u8>>,
}

struct Question {
    controller: Vec<u8>,
    /// `Some(None)` is a refusal.
    answer: Option<Option<Vec<u8>>>,
}

/// Where the player's questions meet the sender's answers.
#[derive(Default)]
struct Desk {
    lines: Mutex<Vec<Line>>,
    questions: Mutex<HashMap<u64, Question>>,
    changed: Condvar,
    next: AtomicU64,
}

/// The [`Ask`] of one video.
struct Caller {
    desk: Arc<Desk>,
    controller: Vec<u8>,
    session: Option<String>,
}

/// Removes the question however the wait ends, so a late answer finds nothing.
struct Asked<'a>(&'a Desk, u64);

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        lock(&self.0.questions).remove(&self.1);
    }
}

const TICK: Duration = Duration::from_millis(50);

impl Ask for Caller {
    fn ask(
        &self,
        target: &Target,
        deadline: Instant,
        wanted: &dyn Fn() -> bool,
    ) -> Option<Vec<u8>> {
        let desk = &*self.desk;
        let id = desk.next.fetch_add(1, Ordering::Relaxed) + 1;
        let event = question(target, id, self.session.as_deref())?;
        lock(&desk.questions).insert(
            id,
            Question {
                controller: self.controller.clone(),
                answer: None,
            },
        );
        let _asked = Asked(desk, id);
        let mut sent = false;
        while wanted() && Instant::now() < deadline {
            // The connection for events can arrive after the video.
            sent = sent
                || lock(&desk.lines)
                    .iter()
                    .rev()
                    .find(|l| l.controller == self.controller && !differ(&l.session, &self.session))
                    .is_some_and(|line| line.outbox.send(event.clone()).is_ok());
            let mut questions = desk
                .changed
                .wait_timeout_while(lock(&desk.questions), TICK, |questions| {
                    questions.get(&id).is_some_and(|q| q.answer.is_none())
                })
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            if let Some(answer) = questions.get_mut(&id)?.answer.take() {
                return answer;
            }
        }
        None
    }
}

/// The request that asks a sender to fetch `target` for us.
fn question(target: &Target, id: u64, session: Option<&str>) -> Option<Vec<u8>> {
    let session = session.unwrap_or_default();
    let mut headers = Dictionary::new();
    headers.insert("X-Playback-Session-Id".into(), session.into());
    let mut request = Dictionary::new();
    request.insert("FCUP_Response_ClientInfo".into(), 1.into());
    request.insert("FCUP_Response_ClientRef".into(), 40_030_004.into());
    request.insert("FCUP_Response_RequestID".into(), id.into());
    request.insert("FCUP_Response_URL".into(), target.to_string().into());
    request.insert("sessionID".into(), 1.into());
    request.insert("FCUP_Response_Headers".into(), headers.into());
    let mut event = Dictionary::new();
    event.insert("sessionID".into(), 1.into());
    event.insert("type".into(), "unhandledURLRequest".into());
    event.insert("request".into(), request.into());
    let body = xml(event).ok()?;
    let mut bytes = format!(
        "POST /event HTTP/1.1\r\nX-Apple-Session-ID: {session}\r\n\
         Content-Type: text/x-apple-plist+xml\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    bytes.extend(body);
    Some(bytes)
}

/// One authorized connection. Dropping it stops the video that it started.
pub struct Session<'a> {
    stage: &'a Stage,
    metrics: Option<crate::telemetry::Metrics>,
    gain: gain::Settings,
    video: routing::Video,
    gate: OutputGate,
    control: std::net::TcpStream,
    grant_deadline: Instant,
    controller: Vec<u8>,
    connection: u64,
    peer: IpAddr,
    local: SocketAddr,
    /// Held only to keep the port in the session reply reachable.
    events: Option<TcpListener>,
    outbox: Option<mpsc::Receiver<Vec<u8>>>,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        lock(&self.stage.desk.lines).retain(|line| line.connection != self.connection);
        self.end(|_| true);
    }
}

type Answer = Result<Response, Status>;

impl Session<'_> {
    pub fn with_metrics(mut self, metrics: Option<crate::telemetry::Metrics>) -> Self {
        self.metrics = metrics;
        self
    }

    pub fn with_output(mut self, gain: gain::Settings, video: routing::Video) -> Self {
        self.gain = gain;
        self.video = video;
        self
    }

    /// A refusal leaves the connection and any current video as they were.
    pub fn handle(&mut self, request: &Request) -> Response {
        let result = match request.route {
            Route::ServerInfo => reply(server_info()),
            Route::Reverse => Ok(self.reverse(request)),
            Route::Play => self.play(request),
            Route::Rate => self.rate(request),
            Route::Scrub => self.scrub(request),
            Route::Position => self.position(request),
            Route::PlaybackInfo => self.playback_info(request),
            Route::Stop => self.stop(request),
            Route::Action => self.action(request),
            Route::SetProperty => {
                // Accepted and without effect, which is what senders expect.
                reply([("errorCode", Value::from(0))])
            }
            Route::Setup => self.setup(&request.body),
            Route::GetParameter | Route::SetParameter => self.parameter(request),
            Route::Record if self.events.is_none() => Err(Status::BadRequest),
            Route::Record | Route::Feedback => Ok(Response::empty(Status::Ok)),
            Route::Teardown => {
                self.events = None;
                self.end(|_| true);
                Ok(Response::empty(Status::Ok))
            }
            _ => Err(Status::NotImplemented),
        };
        result.unwrap_or_else(Response::empty)
    }

    /// Whether mirroring should answer this instead, if it is enabled.
    pub fn declines(&self, request: &Request) -> bool {
        request.route == Route::FairPlaySetup
            || request.route == Route::Record && self.events.is_none()
            || request.route == Route::Setup
                && dictionary(&request.body).is_some_and(|setup| has_streams(&setup))
    }

    /// Whether this connection now carries requests to the sender.
    pub fn is_reversed(&self) -> bool {
        self.outbox.is_some()
    }

    pub fn outgoing(&self) -> Option<Vec<u8>> {
        self.outbox.as_ref()?.try_recv().ok()
    }

    /// Stops the video if this connection started it.
    fn end(&self, also: impl Fn(&Owner) -> bool) {
        let mut owner = lock(&self.stage.owner);
        if owner
            .as_ref()
            .is_some_and(|o| o.connection == self.connection && also(o))
        {
            let _ = self.release(&mut owner);
        }
    }

    fn release(&self, owner: &mut Option<Owner>) -> Result<(), Status> {
        if let Some(previous) = owner.take()
            && let Err(reason) = self.stage.player.stop()
        {
            previous.lease.failed();
            return Err(refused(reason));
        }
        Ok(())
    }

    fn owns(&self, owner: &Owner, request: &Request) -> bool {
        owner.lease.is_current()
            && owner.controller == self.controller
            && !differ(&owner.session, &request.session)
    }

    fn parameter(&self, request: &Request) -> Answer {
        let owner = lock(&self.stage.owner);
        let owner = owner.as_ref().ok_or(Status::Unavailable)?;
        if !self.owns(owner, request) {
            return Err(Status::Forbidden);
        }
        if self.stage.player.status().phase != Phase::Ready {
            return Err(Status::Unavailable);
        }
        Ok(owner.gain.handle(request))
    }

    /// Runs `command` if this sender owns the video.
    fn command(
        &self,
        request: &Request,
        command: impl FnOnce(&Player) -> Result<(), Refusal>,
    ) -> Answer {
        let owner = lock(&self.stage.owner);
        match &*owner {
            None => return Err(Status::BadRequest),
            Some(owner) if !self.owns(owner, request) => return Err(Status::Forbidden),
            Some(_) => {}
        }
        command(&self.stage.player).map_err(refused)?;
        Ok(Response::empty(Status::Ok))
    }

    /// The status, or an idle one for a sender that owns nothing.
    fn playing(&self, request: &Request) -> Playing {
        let owner = lock(&self.stage.owner);
        match &*owner {
            Some(owner) if self.owns(owner, request) => self.stage.player.status(),
            _ => Playing::default(),
        }
    }

    fn setup(&mut self, body: &[u8]) -> Answer {
        let dict = dictionary(body).ok_or(Status::BadRequest)?;
        if has_streams(&dict) {
            return Err(Status::NotImplemented);
        }
        let port = || -> io::Result<u16> {
            let mut local = self.local;
            local.set_port(0);
            let events = TcpListener::bind(local)?;
            let port = events.local_addr()?.port();
            self.events = Some(events);
            Ok(port)
        };
        let port = { port }().map_err(|_| Status::Unavailable)?;
        let mut body = Vec::new();
        Value::Dictionary(
            [("eventPort".to_owned(), Value::from(port))]
                .into_iter()
                .collect(),
        )
        .to_writer_binary(&mut body)
        .map_err(|_| Status::InternalError)?;
        Ok(Response::with_body(
            Status::Ok,
            MediaType::BinaryPlist,
            body,
        ))
    }

    fn reverse(&mut self, request: &Request) -> Response {
        let (outbox, receiver) = mpsc::channel();
        self.outbox = Some(receiver);
        lock(&self.stage.desk.lines).push(Line {
            connection: self.connection,
            controller: self.controller.clone(),
            session: request.session.clone(),
            outbox,
        });
        Response::empty(Status::SwitchingProtocols)
    }

    fn play(&mut self, request: &Request) -> Answer {
        let wish = Wish::parse(&request.body).ok_or(Status::BadRequest)?;
        let target = Target::parse(&wish.location).ok_or(Status::BadRequest)?;
        let policy = self.stage.outputs.policy.clone().with_sender(self.peer);
        // Names are checked when they are resolved.
        if let (Some(address), Some((_, port))) = (target.address(), target.socket())
            && !policy.permits(SocketAddr::new(address, port))
        {
            return Err(Status::Forbidden);
        }
        // `mlhls` is the scheme YouTube's app was seen to use, others are alike.
        if matches!(target.scheme(), Scheme::Sender(_)) && !target.file().ends_with(".m3u8") {
            return Err(Status::BadRequest);
        }
        let track = gain::Track::new(self.gain);
        let gain = track.control();
        let mut item = Item {
            metrics: self.metrics.clone(),
            gain: track,
            video: self.video,
            prepared: None,
            target,
            start: wish.start,
            playing: wish.playing,
            policy,
            ask: Arc::new(Caller {
                desk: self.stage.desk.clone(),
                controller: self.controller.clone(),
                session: request.session.clone(),
            }),
        };
        let mut owner = lock(&self.stage.owner);
        if owner
            .as_ref()
            .is_some_and(|o| o.controller != self.controller)
            && matches!(
                self.stage.player.status().phase,
                Phase::Failed(_) | Phase::Ended
            )
        {
            self.release(&mut owner)?;
        }
        let lease =
            if let Some(current) = owner.as_mut().filter(|o| o.controller == self.controller) {
                current
                    .lease
                    .replace(&self.control, self.grant_deadline)
                    .map_err(|_| Status::Unavailable)?;
                owner.take().ok_or(Status::InternalError)?.lease
            } else {
                // Do not hold the owner lock across the probe or while waiting for
                // the old connection's Drop to stop the player and release its lease.
                let snapshot = self.gate.snapshot().map_err(|_| Status::Unavailable)?;
                drop(owner);
                let _probe = if snapshot.is_some() {
                    if self.gate.policy() == Ownership::Hold {
                        return Err(Status::Unavailable);
                    }
                    let permit = self
                        .stage
                        .probing
                        .try_lock()
                        .map_err(|_| Status::Unavailable)?;
                    item.prepare(
                        self.stage.outputs.clone(),
                        self.stage.hls.clone(),
                        self.stage.profile,
                        self.grant_deadline,
                    )
                    .map_err(|_| Status::Unavailable)?;
                    Some(permit)
                } else {
                    None
                };
                let lease = self
                    .gate
                    .acquire(
                        OutputRoute::Direct,
                        &self.control,
                        self.grant_deadline,
                        Some(snapshot),
                    )
                    .map_err(|_| Status::Unavailable)?;
                owner = lock(&self.stage.owner);
                lease
            };
        if let Err(reason) = self.stage.player.load(item) {
            lease.failed();
            return Err(refused(reason));
        }
        *owner = Some(Owner {
            gain,
            lease,
            controller: self.controller.clone(),
            session: request.session.clone(),
            connection: self.connection,
            item: wish.item,
        });
        Ok(Response::empty(Status::Ok))
    }

    fn rate(&self, request: &Request) -> Answer {
        let rate = number(&request.query, "value").ok_or(Status::BadRequest)?;
        if rate != 0.0 && rate != 1.0 {
            return Err(Status::NotImplemented);
        }
        self.command(request, |player| player.play(rate == 1.0))
    }

    fn scrub(&self, request: &Request) -> Answer {
        let position = number(&request.query, "position")
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            .ok_or(Status::BadRequest)?;
        self.command(request, |player| player.seek(position))
    }

    fn position(&self, request: &Request) -> Answer {
        let playing = self.playing(request);
        let text = format!(
            "duration: {:.6}\r\nposition: {:.6}\r\n",
            playing.duration.unwrap_or_default().as_secs_f64(),
            playing.position.as_secs_f64()
        );
        Ok(Response::with_body(
            Status::Ok,
            MediaType::Parameters,
            text.into_bytes(),
        ))
    }

    fn playback_info(&self, request: &Request) -> Answer {
        reply(describe(&self.playing(request)))
    }

    fn stop(&self, request: &Request) -> Answer {
        let mut owner = lock(&self.stage.owner);
        match &*owner {
            // Stopping twice is no mistake.
            None => return Ok(Response::empty(Status::Ok)),
            Some(owner) if !self.owns(owner, request) => return Err(Status::Forbidden),
            Some(_) => self.release(&mut owner)?,
        }
        Ok(Response::empty(Status::Ok))
    }

    fn action(&self, request: &Request) -> Answer {
        let dict = dictionary(&request.body).ok_or(Status::BadRequest)?;
        let params = dict.get("params").and_then(Value::as_dictionary);
        let params = params.ok_or(Status::BadRequest)?;
        match dict.get("type").and_then(Value::as_string) {
            Some("unhandledURLResponse") => {
                let whole = |name| params.get(name).and_then(Value::as_unsigned_integer);
                let id = whole("FCUP_Response_RequestID").ok_or(Status::BadRequest)?;
                let good = matches!(whole("FCUP_Response_StatusCode"), None | Some(0 | 200));
                let data = params.get("FCUP_Response_Data").and_then(Value::as_data);
                let desk = &self.stage.desk;
                let mut questions = lock(&desk.questions);
                let question = questions
                    .get_mut(&id)
                    .filter(|q| q.controller == self.controller && q.answer.is_none())
                    .ok_or(Status::BadRequest)?;
                question.answer = Some(data.filter(|_| good).map(<[u8]>::to_vec));
                drop(questions);
                desk.changed.notify_all();
                Ok(Response::empty(Status::Ok))
            }
            Some("playlistRemove") => {
                let item = params.get("item").and_then(Value::as_dictionary);
                let uuid = item.and_then(|item| item.get("uuid")?.as_string());
                let mut owner = lock(&self.stage.owner);
                let Some(current) = &*owner else {
                    return Ok(Response::empty(Status::Ok));
                };
                if !self.owns(current, request) {
                    return Err(Status::Forbidden);
                }
                if uuid.is_some() && current.item.as_deref() == uuid {
                    self.release(&mut owner)?;
                }
                Ok(Response::empty(Status::Ok))
            }
            _ => Err(Status::NotImplemented),
        }
    }
}

/// Whether a setup is for mirroring or audio, not for a video by URL.
fn has_streams(setup: &Dictionary) -> bool {
    let mirrors = setup.get("isScreenMirroringSession");
    setup.contains_key("streams") || mirrors.and_then(Value::as_boolean) == Some(true)
}

/// Whether two requests name different sessions. Some name none.
fn differ(one: &Option<String>, other: &Option<String>) -> bool {
    matches!((one, other), (Some(one), Some(other)) if one != other)
}

fn refused(refusal: Refusal) -> Status {
    match refusal {
        Refusal::NothingLoaded | Refusal::OutOfRange => Status::BadRequest,
        Refusal::Broken => Status::InternalError,
    }
}

/// The finite number after `name=`.
fn number(query: &str, name: &str) -> Option<f64> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite())
}

/// What `/play` asks for.
struct Wish {
    location: String,
    start: Start,
    playing: bool,
    item: Option<String>,
}

impl Wish {
    fn parse(body: &[u8]) -> Option<Self> {
        if body.starts_with(b"bplist00") {
            let dict = dictionary(body)?;
            let text = |name| Some(dict.get(name)?.as_string()?.to_owned());
            // A field of the wrong type refuses the request.
            let number = |name| match dict.get(name) {
                None => Some(None),
                Some(Value::Real(value)) => Some(Some(*value)),
                Some(value) => Some(Some(value.as_signed_integer()? as f64)),
            };
            return Self::new(
                text("Content-Location")?,
                number("Start-Position-Seconds")?,
                number("Start-Position")?,
                number("rate")?,
                text("uuid"),
            );
        }
        let text = std::str::from_utf8(body).ok()?;
        let field = |name| {
            text.lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.trim())
        };
        let part = match field("Start-Position") {
            Some(value) => Some(value.parse().ok()?),
            None => None,
        };
        Self::new(
            field("Content-Location")?.to_owned(),
            None,
            part,
            None,
            None,
        )
    }

    fn new(
        location: String,
        seconds: Option<f64>,
        part: Option<f64>,
        rate: Option<f64>,
        item: Option<String>,
    ) -> Option<Self> {
        let start = match (seconds, part) {
            (Some(seconds), _) => Start::At(Duration::try_from_secs_f64(seconds).ok()?),
            (None, Some(part)) if (0.0..=1.0).contains(&part) => Start::Fraction(part),
            (None, Some(_)) => return None,
            (None, None) => Start::At(Duration::ZERO),
        };
        Some(Self {
            location,
            start,
            playing: rate != Some(0.0),
            item,
        })
    }
}

fn describe(playing: &Playing) -> Vec<(&'static str, Value)> {
    let seconds = |time: Duration| Value::Real(time.as_secs_f64());
    let range = |start: Duration, length: Duration| {
        let range = [("start", seconds(start)), ("duration", seconds(length))];
        let range = range.map(|(key, value)| (key.to_owned(), value));
        Value::Array(vec![Value::Dictionary(range.into_iter().collect())])
    };
    let ready = matches!(playing.phase, Phase::Ready | Phase::Ended);
    let mut out = vec![("readyToPlay", ready.into())];
    match playing.phase {
        Phase::Idle => return out,
        Phase::Failed(reason) => {
            let error = [
                ("code", Value::from(reason as i64)),
                ("domain", "openplayd".into()),
            ];
            let error = error.map(|(key, value)| (key.to_owned(), value));
            out.push(("error", Value::Dictionary(error.into_iter().collect())));
            return out;
        }
        Phase::Loading | Phase::Ready | Phase::Ended => {}
    }
    let filling = playing.wanted && !playing.advancing && playing.phase != Phase::Ended;
    out.extend([
        ("position", seconds(playing.position)),
        (
            "rate",
            Value::Real(if playing.advancing { 1.0 } else { 0.0 }),
        ),
        ("playbackBufferEmpty", filling.into()),
        ("playbackBufferFull", false.into()),
        ("playbackLikelyToKeepUp", (!filling).into()),
        ("stallCount", playing.stalls.into()),
    ]);
    if let Some(duration) = playing.duration {
        out.extend([
            ("duration", seconds(duration)),
            (
                "loadedTimeRanges",
                range(playing.position, playing.buffered),
            ),
            ("seekableTimeRanges", range(Duration::ZERO, duration)),
        ]);
    }
    out
}

fn server_info() -> [(&'static str, Value); 4] {
    use crate::discovery::native::{DIRECT_FEATURES, MODEL, PROTOCOL_VERSION, SOURCE_VERSION};
    [
        ("features", DIRECT_FEATURES.into()),
        ("model", MODEL.into()),
        ("protovers", PROTOCOL_VERSION.into()),
        ("srcvers", SOURCE_VERSION.into()),
    ]
}

fn xml(dict: Dictionary) -> Result<Vec<u8>, Status> {
    let mut body = Vec::new();
    Value::Dictionary(dict)
        .to_writer_xml(&mut body)
        .map_err(|_| Status::InternalError)?;
    Ok(body)
}

fn reply(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Answer {
    let fields = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value));
    let body = xml(fields.collect())?;
    Ok(Response::with_body(Status::Ok, MediaType::XmlPlist, body))
}
