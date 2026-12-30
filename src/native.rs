//! Native admission: joins the bounded wire contract, the pairing provider and
//! the session registry. Each media route requires a separate opt-in.
#[cfg(feature = "mirroring")]
use crate::output::video::{self, Profile};
use crate::{
    auth::native::{NativeProvider, Pairing, Requests},
    control::native::{Accepts, Decoder, MediaType, Reject, Request, Response, Route, Status},
    discovery::native::{FEATURES, MODEL, NativeIdentity},
    session::{Command, ConnectionId, Phase, Registry, SessionId, Shutdown, State},
    telemetry::Metrics,
    transport::native::{MAX_IDLE, NativeControl, REQUEST_LIMIT, write_by},
};
use cidermill_airplay::{cipher::EncryptedTransport, pairing::SessionKeys};
use std::{
    io::{self, Read},
    net::TcpStream,
    time::{Duration, Instant},
};

/// Time a sender has to finish pairing, including a person typing the PIN.
const AUTH_TIMEOUT: Duration = Duration::from_secs(300);
/// A connection must pair again after this long.
const GRANT_LIFETIME: Duration = Duration::from_secs(4 * 3600);
/// Longest single wait on an authorized connection. A failed video worker closes
/// the socket, and Windows may not wake a read that is already blocked.
const CLOSE_POLL: Duration = Duration::from_secs(1);
/// The same while requests to the sender may have to go out.
#[cfg(feature = "direct")]
const EVENT_POLL: Duration = Duration::from_millis(20);

#[cfg(feature = "mirroring")]
use crate::session::{
    feedback::FeedbackTimeout,
    ownership::{OutputGate, Ownership},
};

/// A terminal prompt's lifetime, not a grant or an authentication result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PinEvent {
    Shown,
    Ended,
}

type PinObserver = dyn Fn(PinEvent) + Send + Sync;

// Scoped to authorization, never the longer-lived playback session.
struct Prompt<'a>(&'a PinObserver);

impl Drop for Prompt<'_> {
    fn drop(&mut self) {
        (self.0)(PinEvent::Ended);
    }
}

/// One pairing identity shared by every connection of this process.
pub struct Receiver {
    metrics: Option<Metrics>,
    #[cfg(feature = "mirroring")]
    output_gate: OutputGate,
    pairing: Pairing,
    origin: Instant,
    auth_timeout: Duration,
    show_pin: Box<dyn Fn(&str) + Send + Sync>,
    pin_events: Option<Box<PinObserver>>,
    #[cfg(feature = "mirroring")]
    mirror: Option<crate::mirror::Outputs>,
    #[cfg(feature = "mirroring")]
    gain: crate::output::gain::Settings,
    #[cfg(feature = "mirroring")]
    routing: crate::output::routing::Routing,
    #[cfg(feature = "mirroring")]
    music: Option<crate::music::Stage>,
    #[cfg(all(unix, feature = "mirroring"))]
    exports: Option<crate::export::Exports>,
    #[cfg(feature = "mirroring")]
    mirror_profile: Profile,
    #[cfg(feature = "mirroring")]
    video_observer: video::stats::session::Observer,
    #[cfg(feature = "direct")]
    direct: Option<crate::direct::Stage>,
}

/// What a verified sender proved and derived.
struct Verified {
    socket: TcpStream,
    channel: EncryptedTransport,
    #[cfg_attr(not(feature = "mirroring"), expect(dead_code))]
    keys: SessionKeys,
    #[cfg_attr(not(feature = "direct"), expect(dead_code))]
    controller: Vec<u8>,
}

type Sessions = Registry<NativeProvider, Close>;

/// Closing the socket also wakes a blocked read or write.
struct Close(TcpStream);

impl Shutdown for Close {
    fn run(&mut self, phase: Phase) -> io::Result<()> {
        if phase == Phase::CancelReaders {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
        }
        Ok(())
    }
}

impl Receiver {
    /// `show_pin` must reach only the person operating this receiver.
    pub fn new(show_pin: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self::with_limits(AUTH_TIMEOUT, GRANT_LIFETIME, show_pin)
    }

    /// Observe prompt visibility without receiving the PIN. One Shown/Ended pair
    /// per prompt; concurrent connections may overlap, so count active prompts.
    /// The callback runs on connection workers and must not block or panic.
    pub fn with_pin_events(mut self, notify: impl Fn(PinEvent) + Send + Sync + 'static) -> Self {
        self.pin_events = Some(Box::new(notify));
        self
    }

    /// Set the exact AirPlay picker and /info name, independently of credentials.
    /// One DNS-SD label: 1–63 UTF-8 bytes, no surrounding whitespace,
    /// control characters or leading hyphen. Configure before binding.
    pub fn with_name(mut self, name: &str) -> io::Result<Self> {
        if name.is_empty()
            || name.len() > 63
            || name.trim() != name
            || name.starts_with('-')
            || name.chars().any(char::is_control)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.pairing.set_name(name);
        Ok(self)
    }

    /// Select the protected identity before calling `identity` or binding.
    /// Keep a clone of `store` for local listing and revocation.
    pub fn with_trust(mut self, store: crate::auth::trust::Store) -> Self {
        self.pairing = self.pairing.with_trust(store);
        self
    }

    /// As [`Receiver::new`], with shorter limits. Longer ones are capped at its
    /// defaults.
    pub fn with_limits(
        auth_timeout: Duration,
        grant_lifetime: Duration,
        show_pin: impl Fn(&str) + Send + Sync + 'static,
    ) -> Self {
        let auth_timeout = auth_timeout.min(AUTH_TIMEOUT);
        let grant_lifetime = grant_lifetime.min(GRANT_LIFETIME);
        Self {
            metrics: None,
            #[cfg(feature = "mirroring")]
            output_gate: OutputGate::new(Ownership::Hold),
            pairing: Pairing::new(grant_lifetime).describe(FEATURES, MODEL),
            origin: Instant::now(),
            auth_timeout,
            show_pin: Box::new(show_pin),
            pin_events: None,
            #[cfg(feature = "mirroring")]
            mirror: None,
            #[cfg(feature = "mirroring")]
            gain: Default::default(),
            #[cfg(feature = "mirroring")]
            routing: Default::default(),
            #[cfg(feature = "mirroring")]
            music: None,
            #[cfg(all(unix, feature = "mirroring"))]
            exports: None,
            #[cfg(feature = "mirroring")]
            mirror_profile: Profile::MIRROR,
            #[cfg(feature = "mirroring")]
            video_observer: Default::default(),
            #[cfg(feature = "direct")]
            direct: None,
        }
    }

    pub(crate) fn with_metrics(mut self, metrics: Option<Metrics>) -> Self {
        self.metrics = metrics;
        self
    }

    /// Supply a receiver-local gate shared with a supporting desktop backend.
    /// This replaces both ownership and feedback settings. Call last when
    /// configuring those policies, before serving any connection.
    #[cfg(feature = "mirroring")]
    pub fn with_output_gate(mut self, gate: OutputGate) -> Self {
        self.output_gate = gate;
        self
    }

    /// Serialize output ownership across all media routes. Hold is the default.
    #[cfg(feature = "mirroring")]
    pub fn with_ownership(mut self, policy: Ownership) -> Self {
        self.output_gate = OutputGate::with_timeout(policy, self.output_gate.timeout());
        self
    }

    /// Opt in to sender feedback expiry. Use FeedbackTimeout::default() for
    /// the 15 second compatibility setting. Other deadlines are independent.
    #[cfg(feature = "mirroring")]
    pub fn with_feedback_timeout(mut self, timeout: FeedbackTimeout) -> Self {
        self.output_gate = OutputGate::with_timeout(self.output_gate.policy(), timeout);
        self
    }

    /// Choose picture presentation and audio clocks independently. The
    /// reported latency never shifts a deadline.
    #[cfg(feature = "mirroring")]
    pub fn with_routing(mut self, routing: crate::output::routing::Routing) -> Self {
        self.routing = routing;
        self
    }

    /// Set the starting level and limiter for each new audio owner.
    #[cfg(feature = "mirroring")]
    pub fn with_gain(mut self, settings: crate::output::gain::Settings) -> Self {
        self.gain = settings;
        self
    }

    /// Lets a paired sender start screen video, and sound if that has an output.
    /// Experimental. Advertises exactly those, and shortens PINs.
    #[cfg(feature = "mirroring")]
    pub fn with_mirroring(mut self, outputs: crate::mirror::Outputs) -> Self {
        self.mirror_profile = Profile::MIRROR;
        self.mirror = Some(outputs);
        let features = self.features();
        self.pairing = self.pairing.describe(features, MODEL).with_short_pin();
        self
    }

    /// Enables standalone realtime ALAC only after the selected sink and
    /// decoder pass validation. Does not enable mirroring or buffered audio.
    #[cfg(feature = "mirroring")]
    pub fn with_music(mut self, output: crate::music::Output) -> io::Result<Self> {
        self.music = Some(crate::music::Stage::new(output)?);
        let features = self.features();
        self.pairing = self.pairing.describe(features, MODEL).with_short_pin();
        Ok(self)
    }

    /// Operator consent for owned, clear mirror sessions only. No direct playback tap.
    #[cfg(all(unix, feature = "mirroring"))]
    pub fn with_exports(mut self, exports: crate::export::Exports) -> Self {
        self.exports = Some(exports);
        self
    }

    /// Install one nonblocking observer, before serving. Emits a summary
    /// at mirror stream close or when a profiled direct item is retired.
    /// Returns false rather than silently replacing an earlier observer.
    #[cfg(feature = "mirroring")]
    pub fn observe_video(
        &self,
        observe: impl Fn(video::stats::Report) + Send + Sync + 'static,
    ) -> bool {
        self.video_observer.set(Box::new(observe)).is_ok()
    }

    /// As [Self::with_mirroring], for a profile checked against the host's output.
    #[cfg(feature = "mirroring")]
    pub fn with_mirror_profile(
        self,
        outputs: crate::mirror::Outputs,
        profile: Profile,
    ) -> Result<Self, video::Error> {
        if profile.route() != video::Route::Mirror {
            return Err(video::Error::Route);
        }
        let mut receiver = self.with_mirroring(outputs);
        receiver.mirror_profile = profile;
        Ok(receiver)
    }

    /// Lets a paired sender play videos by URL. Experimental. Advertises exactly
    /// that, shortens PINs and remembers paired senders until the process ends.
    #[cfg(feature = "direct")]
    pub fn with_direct(self, outputs: crate::direct::Outputs) -> Self {
        self.with_direct_hls(outputs, Default::default())
    }

    /// As [Self::with_direct], with receiver-local audio preferences for every master.
    #[cfg(feature = "direct")]
    pub fn with_direct_hls(self, outputs: crate::direct::Outputs, hls: crate::direct::Hls) -> Self {
        self.install_direct(outputs, hls, None)
    }
    #[cfg(feature = "direct")]
    pub fn with_direct_profile(
        self,
        outputs: crate::direct::Outputs,
        profile: Profile,
    ) -> Result<Self, video::Error> {
        self.with_direct_hls_profile(outputs, Default::default(), profile)
    }
    /// Route-checked direct playout. A sink expecting different raw frame
    /// boundaries cannot safely receive the chosen profile.
    #[cfg(feature = "direct")]
    pub fn with_direct_hls_profile(
        self,
        outputs: crate::direct::Outputs,
        hls: crate::direct::Hls,
        profile: Profile,
    ) -> Result<Self, video::Error> {
        if outputs.picture != profile.picture()? {
            return Err(video::Error::Dimensions);
        }
        Ok(self.install_direct(outputs, hls, Some(profile)))
    }

    #[cfg(feature = "direct")]
    fn install_direct(
        mut self,
        outputs: crate::direct::Outputs,
        hls: crate::direct::Hls,
        profile: Option<Profile>,
    ) -> Self {
        self.direct = Some(crate::direct::Stage::new(
            outputs,
            hls,
            profile,
            self.video_observer.clone(),
        ));
        let features = self.features();
        self.pairing = self
            .pairing
            .describe(features, MODEL)
            .with_short_pin()
            .with_memory();
        self
    }

    /// Claims only what this receiver serves.
    #[cfg(feature = "mirroring")]
    fn features(&self) -> u64 {
        let mut features = FEATURES;
        if self.music.is_some() {
            features |= crate::discovery::native::MUSIC_FEATURES;
        }
        if let Some(outputs) = &self.mirror {
            features |= mirror_features(outputs);
        }
        #[cfg(feature = "direct")]
        if let Some(stage) = &self.direct {
            features |= crate::discovery::native::DIRECT_FEATURES;
            if stage.has_sound() {
                features |= crate::discovery::native::DIRECT_SOUND;
            }
        }
        features
    }

    /// The public identity to advertise.
    pub fn identity(&self) -> io::Result<NativeIdentity> {
        let mut identity = NativeIdentity::new(
            self.pairing.device_id(),
            self.pairing.identifier(),
            self.pairing.public_key(),
        )?;
        identity.name = self.pairing.name().to_owned();
        #[cfg(feature = "mirroring")]
        return Ok(identity.claiming(self.features()));
        #[cfg(not(feature = "mirroring"))]
        Ok(identity)
    }

    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    /// Serves one connection until it closes, is denied or its grant expires.
    /// Every return path drops the registry, which cancels the attempt.
    pub fn serve(&self, socket: TcpStream) -> io::Result<()> {
        self.pairing.refresh_trust().map_err(|_| denied())?;
        let (provider, requests) = self.pairing.attempt(socket.peer_addr()?.ip());
        let mut sessions = Sessions::new(1, self.auth_timeout);
        let started = self.now();
        sessions.advance_to(started).map_err(|_| denied())?;
        let id = sessions
            .connect(ConnectionId(0), provider, Close(socket.try_clone()?))
            .map_err(|_| denied())?;
        sessions
            .step(&id, Command::Authorize)
            .map_err(|_| denied())?;

        let deadline = started + self.auth_timeout;
        let control = NativeControl::new(socket, self.origin + deadline);
        #[cfg(feature = "direct")]
        let control = match self.direct {
            Some(_) => control.accepting_http(),
            None => control,
        };
        match self.authorize(control, requests, &mut sessions, &id)? {
            Some(verified) => self.authorized(verified, &mut sessions, &id),
            None => Ok(()),
        }
    }

    fn authorize(
        &self,
        mut control: NativeControl,
        mut requests: Requests,
        sessions: &mut Sessions,
        id: &SessionId,
    ) -> io::Result<Option<Verified>> {
        let mut attempt = None;
        let mut prompt = None;
        loop {
            let Some(request) = control.receive(MAX_IDLE)? else {
                return Ok(None);
            };
            if request.route == Route::Options {
                control.reply(&Response::empty(Status::Ok))?;
                continue;
            }
            if request.route == Route::Info {
                control.reply(&self.info()?)?;
                continue;
            }
            // One attempt may span several requests. Include abandoned attempts,
            // but not connections that only query OPTIONS or /info.
            if let Some(metrics) = &self.metrics {
                attempt.get_or_insert_with(|| metrics.pairing());
            }
            let now = self.now();
            let Ok(reply) = requests.handle(request.route.path(), &request.body, now) else {
                control.reply(&Response::empty(Status::BadRequest))?;
                return Err(denied());
            };
            if let Some(pin) = &reply.pin {
                (self.show_pin)(pin.digits());
                if let Some(notify) = self.pin_events.as_deref() {
                    prompt.get_or_insert_with(|| {
                        notify(PinEvent::Shown);
                        Prompt(notify)
                    });
                }
            }
            if reply.pin_consumed {
                // Setup and verification may be separated by an idle connection.
                drop(prompt.take());
            }
            let status = match reply.status {
                200 => Status::Ok,
                503 => Status::Unavailable,
                _ => Status::InternalError,
            };
            let response = if reply.body.is_empty() {
                Response::empty(status)
            } else {
                Response::with_body(status, MediaType::OctetStream, reply.body)
            };
            if let (Some(channel), Some(keys), Some(controller)) =
                (reply.channel, reply.keys, reply.controller)
            {
                // The registry decides before the sender learns it succeeded.
                sessions.advance_to(self.now()).map_err(|_| denied())?;
                if sessions.state(id) != Some(State::Ready) {
                    return Err(denied());
                }
                control.reply(&response)?;
                let socket = control.into_encrypted()?;
                if let Some(attempt) = attempt {
                    attempt.verified();
                }
                return Ok(Some(Verified {
                    socket,
                    channel,
                    keys,
                    controller,
                }));
            }
            // A refusal still has to reach the sender before cleanup closes it.
            control.reply(&response)?;
            sessions.advance_to(self.now()).map_err(|_| denied())?;
            if sessions.state(id).is_none() {
                return Err(denied());
            }
        }
    }

    /// Every return path releases the media resources and registry grant.
    fn authorized(
        &self,
        verified: Verified,
        sessions: &mut Sessions,
        id: &SessionId,
    ) -> io::Result<()> {
        let expiry = sessions.grant_deadline(id).ok_or_else(denied)?;
        #[cfg(feature = "mirroring")]
        let grant_deadline = self.origin + expiry;
        // A slow reader must not hold revoked media open for REQUEST_LIMIT.
        let write_limit = if self.pairing.revocable() {
            CLOSE_POLL
        } else {
            REQUEST_LIMIT
        };
        let Verified {
            mut socket,
            mut channel,
            ..
        } = verified;
        #[cfg_attr(not(feature = "mirroring"), expect(unused_mut))]
        let mut accepts = Accepts::default();
        #[cfg(feature = "mirroring")]
        let mut mirror = match &self.mirror {
            Some(outputs) => {
                accepts.media = true;
                let control = socket.try_clone()?;
                let session = crate::mirror::Session::new(control, verified.keys, outputs)
                    .with_metrics(self.metrics.clone())
                    .with_profile(
                        self.mirror_profile.routed(self.routing.video),
                        self.video_observer.clone(),
                    )
                    .with_gain(self.gain)
                    .with_routing(self.routing)
                    .with_admission(self.output_gate.clone(), grant_deadline);
                #[cfg(unix)]
                let session = session.with_exports(self.exports.as_ref());
                Some(session)
            }
            None => None,
        };
        #[cfg(feature = "direct")]
        let mut direct = match &self.direct {
            Some(stage) => {
                accepts = Accepts {
                    media: true,
                    direct: true,
                    http: true,
                };
                let (peer, local) = (socket.peer_addr()?, socket.local_addr()?);
                Some(
                    stage
                        .join(
                            verified.controller,
                            peer,
                            local,
                            self.output_gate.clone(),
                            socket.try_clone()?,
                            grant_deadline,
                        )
                        .with_output(self.gain, self.routing.video)
                        .with_metrics(self.metrics.clone()),
                )
            }
            None => None,
        };
        // Re-evaluate on every request and read, including early wakeups from
        // a deadline that has since been renewed or replaced.
        #[cfg(feature = "mirroring")]
        let deadline_for = |control: &TcpStream, feedback| -> io::Result<Duration> {
            let deadline = self
                .output_gate
                .feedback_deadline(control, Instant::now(), feedback)
                .map_err(|_| io::ErrorKind::TimedOut)?;
            Ok(deadline.map_or(expiry, |d| {
                expiry.min(d.saturating_duration_since(self.origin))
            }))
        };
        #[cfg(not(feature = "mirroring"))]
        let deadline_for = |_: &TcpStream, _: bool| -> io::Result<Duration> { Ok(expiry) };
        #[cfg(feature = "mirroring")]
        let music_clock = crate::media::VirtualClock::default();
        #[cfg(feature = "mirroring")]
        let mut music = self.music.as_ref().map(|stage| {
            accepts.media = true;
            crate::music::Session::new(stage, &music_clock, self.output_gate.clone())
                .with_output(self.gain, self.routing.music)
                .with_metrics(self.metrics.clone())
        });
        let mut decoder = Decoder::accepting(accepts);
        #[cfg(all(unix, feature = "mirroring"))]
        {
            decoder.capture_control = mirror.is_some()
                && self
                    .exports
                    .as_ref()
                    .is_some_and(crate::export::Exports::exports_control);
        }
        let mut chunk = [0; 4096];
        let mut started: Option<Duration> = None;
        loop {
            // The registry owns the grant, so expiry is its decision.
            self.check_grant(sessions, id)?;
            #[cfg(feature = "direct")]
            while let Some(event) = direct.as_ref().and_then(crate::direct::Session::outgoing) {
                self.check_grant(sessions, id)?;
                let sealed = channel.seal(&event).map_err(|_| denied())?;
                let deadline = deadline_for(&socket, false)?.min(self.now() + write_limit);
                write_by(&mut socket, &sealed, self.origin + deadline)?;
            }
            // Never format provider errors: open the frame or drop the peer.
            while let Some(plain) = channel.open_next().map_err(|_| denied())? {
                // Only replies to our requests arrive here, and nothing in them matters.
                #[cfg(feature = "direct")]
                if direct.as_ref().is_some_and(|d| d.is_reversed()) {
                    continue;
                }
                decoder.push(&plain);
                loop {
                    let next = decoder.next_request();
                    let feedback =
                        matches!(&next, Ok(Some(request)) if request.route == Route::Feedback);
                    if feedback {
                        self.check_grant(sessions, id)?;
                    }
                    deadline_for(&socket, feedback)?;
                    let (response, echo, close) = match next {
                        Ok(None) => break,
                        Ok(Some(Request {
                            route: Route::Info,
                            echo,
                            ..
                        })) => (self.info()?, echo, false),
                        #[cfg(feature = "mirroring")]
                        Ok(Some(request))
                            if !mirror.as_ref().is_some_and(|m| m.is_engaged())
                                && music.as_ref().is_some_and(|m| m.claims(&request)) =>
                        {
                            self.check_grant(sessions, id)?;
                            let session = music.as_mut().ok_or_else(denied)?;
                            let handled =
                                session.handle(&socket, &request, self.now(), id, grant_deadline);
                            decoder.music_parameters(session.active());
                            match handled {
                                Ok(response) => (response, request.echo, false),
                                Err(status) => (Response::empty(status), request.echo, true),
                            }
                        }
                        #[cfg(feature = "direct")]
                        Ok(Some(request))
                            if direct.is_some()
                                && request.route != Route::Options
                                && (request.route.is_direct()
                                    || !mirror.as_ref().is_some_and(|m| {
                                        m.is_engaged()
                                            || direct.as_ref().is_some_and(|d| d.declines(&request))
                                    })) =>
                        {
                            self.check_grant(sessions, id)?;
                            let handled = direct.as_mut().map(|d| d.handle(&request));
                            let response =
                                handled.unwrap_or(Response::empty(Status::NotImplemented));
                            (response, request.echo, false)
                        }
                        #[cfg(feature = "mirroring")]
                        Ok(Some(request)) if mirror.is_some() => {
                            // Media must not start on a grant that just ended.
                            self.check_grant(sessions, id)?;
                            let handled = mirror.as_mut().map(|m| m.handle(&request));
                            match handled.unwrap_or(Err(Status::NotImplemented)) {
                                Ok(response) => (response, request.echo, false),
                                Err(status) => (Response::empty(status), request.echo, true),
                            }
                        }
                        Ok(Some(Request { echo, .. })) => {
                            (Response::empty(Status::NotImplemented), echo, true)
                        }
                        Err(Reject { status, echo }) => {
                            let status = match status {
                                Status::AuthorizationRequired => Status::NotImplemented,
                                other => other,
                            };
                            (Response::empty(status), echo, true)
                        }
                    };
                    // One frame can hold many requests, so check before each reply.
                    self.check_grant(sessions, id)?;
                    let sealed = channel
                        .seal(&response.encode(&echo))
                        .map_err(|_| denied())?;
                    let deadline = deadline_for(&socket, false)?.min(self.now() + write_limit);
                    write_by(&mut socket, &sealed, self.origin + deadline)?;
                    // Any bytes left over belong to the next request.
                    started = Some(self.now());
                    if close {
                        return Err(io::ErrorKind::Unsupported.into());
                    }
                }
            }
            if channel.buffered() == 0 && decoder.is_empty() {
                started = None;
            }
            let until = deadline_for(&socket, false)?;
            let limit = started.map_or(until, |first| until.min(first + REQUEST_LIMIT));
            let remaining = limit.saturating_sub(self.now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            #[cfg_attr(not(feature = "mirroring"), expect(unused_mut))]
            let mut poll = CLOSE_POLL;
            #[cfg(feature = "mirroring")]
            if let Some(music) = &mut music {
                self.check_grant(sessions, id)?;
                music.poll(self.now())?;
                if music.active() {
                    poll = Duration::from_millis(2);
                }
            }
            #[cfg(feature = "direct")]
            if direct.as_ref().is_some_and(|d| d.is_reversed()) {
                poll = EVENT_POLL;
            }
            socket.set_read_timeout(Some(remaining.min(poll)))?;
            match socket.read(&mut chunk) {
                Ok(0) if started.is_none() => return Ok(()),
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => {
                    started.get_or_insert_with(|| self.now());
                    channel.push(&chunk[..count]);
                }
                // Recheck the deadline: a wakeup can be early or interrupted.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn check_grant(&self, sessions: &mut Sessions, id: &SessionId) -> io::Result<()> {
        self.pairing.refresh_trust().map_err(|_| denied())?;
        sessions.advance_to(self.now()).map_err(|_| denied())?;
        if sessions.state(id) != Some(State::Ready) {
            return Err(denied());
        }
        Ok(())
    }

    fn info(&self) -> io::Result<Response> {
        #[cfg(feature = "mirroring")]
        let shows = self.mirror.is_some();
        #[cfg(feature = "direct")]
        let shows = shows || self.direct.is_some();
        #[cfg(feature = "mirroring")]
        let displays =
            shows.then(|| crate::mirror::display(self.mirror_profile.routed(self.routing.video)));
        #[cfg(not(feature = "mirroring"))]
        let displays = None;
        #[cfg(feature = "mirroring")]
        let audio = self
            .mirror
            .as_ref()
            .is_some_and(|outputs| outputs.sound.is_some());
        #[cfg(feature = "direct")]
        let audio = audio
            || self
                .direct
                .as_ref()
                .is_some_and(crate::direct::Stage::has_sound);
        #[cfg(feature = "mirroring")]
        let latency = audio.then_some(self.routing.latency_micros());
        #[cfg(not(feature = "mirroring"))]
        let latency = None;
        let body = self
            .pairing
            .info_with_latency(&self.identity()?.txt(), displays, latency)?;
        Ok(Response::with_body(
            Status::Ok,
            MediaType::BinaryPlist,
            body,
        ))
    }
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

/// Claims sound only when there is an output for it.
#[cfg(feature = "mirroring")]
fn mirror_features(outputs: &crate::mirror::Outputs) -> u64 {
    use crate::discovery::native::{MIRROR_FEATURES, SOUND_FEATURES};
    match outputs.sound {
        Some(_) => MIRROR_FEATURES | SOUND_FEATURES,
        None => MIRROR_FEATURES,
    }
}
