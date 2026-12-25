//! Native admission: joins the bounded wire contract, the pairing provider and
//! the session registry. Authorizes senders only. It has no media route yet.
use crate::{
    auth::native::{NativeProvider, Pairing, Requests},
    control::native::{Decoder, MediaType, Reject, Request, Response, Route, Status},
    discovery::native::{FEATURES, MODEL, NativeIdentity},
    probe,
    session::{Command, ConnectionId, Phase, Registry, SessionId, Shutdown, State},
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

/// One pairing identity shared by every connection of this process.
pub struct Receiver {
    pairing: Pairing,
    origin: Instant,
    auth_timeout: Duration,
    grant_lifetime: Duration,
    show_pin: Box<dyn Fn(&str) + Send + Sync>,
    probe: bool,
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
            pairing: Pairing::new(grant_lifetime).describe(FEATURES, MODEL),
            origin: Instant::now(),
            auth_timeout,
            grant_lifetime,
            show_pin: Box::new(show_pin),
            probe: false,
        }
    }

    /// TEMPORARY M9 experiment: advertise screen mirroring and record requests.
    pub fn mirroring_probe(show_pin: impl Fn(&str) + Send + Sync + 'static) -> Self {
        let mut receiver = Self::new(show_pin);
        receiver.pairing = Pairing::new(receiver.grant_lifetime).describe(probe::features(), MODEL);
        if std::env::var_os("OPENPLAYD_PROBE_LONG_PIN").is_none() {
            receiver.pairing = receiver.pairing.with_short_pin();
        }
        receiver.probe = true;
        probe::HEADERS.store(true, std::sync::atomic::Ordering::Relaxed);
        receiver
    }

    /// The public identity to advertise.
    pub fn identity(&self) -> io::Result<NativeIdentity> {
        let identity = NativeIdentity::new(
            self.pairing.device_id(),
            self.pairing.identifier(),
            self.pairing.public_key(),
        )?;
        Ok(identity.with_features(if self.probe {
            probe::features()
        } else {
            FEATURES
        }))
    }

    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    /// Serves one connection until it closes, is denied or its grant expires.
    /// Every return path drops the registry, which cancels the attempt.
    pub fn serve(&self, socket: TcpStream) -> io::Result<()> {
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
        if self.probe {
            probe::note("new connection");
        }
        match self.authorize(control, requests, &mut sessions, &id)? {
            Some((socket, channel, keys)) if self.probe => {
                let info = self.info_body()?;
                probe::observe(socket, channel, &keys, &info)
            }
            Some((socket, channel, _)) => self.authorized(socket, channel, &mut sessions, &id),
            None => Ok(()),
        }
    }

    fn authorize(
        &self,
        mut control: NativeControl,
        mut requests: Requests,
        sessions: &mut Sessions,
        id: &SessionId,
    ) -> io::Result<Option<(TcpStream, EncryptedTransport, SessionKeys)>> {
        loop {
            let received = control.receive(MAX_IDLE);
            if self.probe {
                match &received {
                    Ok(Some(r)) => probe::note(&format!("plaintext request: {}", r.route.path())),
                    Ok(None) => probe::note("sender closed before pairing finished"),
                    Err(_) => probe::note(&format!(
                        "refused: {}",
                        control.refused().unwrap_or("timeout or bad framing")
                    )),
                }
            }
            let Some(request) = received? else {
                return Ok(None);
            };
            if request.route == Route::Options {
                // TEMPORARY M9 experiment: a Mac's log shows that 470 here is
                // what makes it ask for a PIN. An iPhone closed after a 200.
                control.reply(&Response::empty(if self.probe {
                    Status::AuthorizationRequired
                } else {
                    Status::Ok
                }))?;
                // The iPhone asks its user for a code on the 470 alone.
                if self.probe {
                    let now = self.now();
                    if let Ok(reply) = requests.handle("/pair-pin-start", &[], now) {
                        if let Some(pin) = &reply.pin {
                            (self.show_pin)(pin.digits());
                        }
                    }
                }
                continue;
            }
            if request.route == Route::Info {
                control.reply(&self.info()?)?;
                continue;
            }
            let now = self.now();
            let Ok(reply) = requests.handle(request.route.path(), &request.body, now) else {
                control.reply(&Response::empty(Status::BadRequest))?;
                return Err(denied());
            };
            if let Some(pin) = &reply.pin {
                (self.show_pin)(pin.digits());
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
            if let (Some(channel), Some(keys)) = (reply.channel, reply.keys) {
                // The registry decides before the sender learns it succeeded.
                sessions.advance_to(now).map_err(|_| denied())?;
                if sessions.state(id) != Some(State::Ready) {
                    return Err(denied());
                }
                control.reply(&response)?;
                return Ok(Some((control.into_encrypted()?, channel, keys)));
            }
            // A refusal still has to reach the sender before cleanup closes it.
            control.reply(&response)?;
            sessions.advance_to(self.now()).map_err(|_| denied())?;
            if sessions.state(id).is_none() {
                return Err(denied());
            }
        }
    }

    /// Keeps an authorized control channel open. Only `/info` has a handler.
    fn authorized(
        &self,
        mut socket: TcpStream,
        mut channel: EncryptedTransport,
        sessions: &mut Sessions,
        id: &SessionId,
    ) -> io::Result<()> {
        let expiry = self.now() + self.grant_lifetime;
        let mut decoder = Decoder::default();
        let mut chunk = [0; 4096];
        let mut started: Option<Duration> = None;
        loop {
            // The registry owns the grant, so expiry is its decision.
            self.check_grant(sessions, id)?;
            // Never format provider errors: open the frame or drop the peer.
            while let Some(plain) = channel.open_next().map_err(|_| denied())? {
                decoder.push(&plain);
                loop {
                    let (response, cseq, close) = match decoder.next_request() {
                        Ok(None) => break,
                        Ok(Some(Request {
                            route: Route::Info,
                            cseq,
                            ..
                        })) => (self.info()?, Some(cseq), false),
                        Ok(Some(Request { cseq, .. })) => {
                            (Response::empty(Status::NotImplemented), Some(cseq), true)
                        }
                        Err(Reject { status, cseq }) => {
                            let status = match status {
                                Status::AuthorizationRequired => Status::NotImplemented,
                                other => other,
                            };
                            (Response::empty(status), cseq, true)
                        }
                    };
                    // One frame can hold many requests, so check before each reply.
                    self.check_grant(sessions, id)?;
                    let sealed = channel
                        .seal(&response.encode(cseq.as_ref()))
                        .map_err(|_| denied())?;
                    let deadline = expiry.min(self.now() + REQUEST_LIMIT);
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
            let limit = started.map_or(expiry, |first| expiry.min(first + REQUEST_LIMIT));
            let remaining = limit.saturating_sub(self.now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            socket.set_read_timeout(Some(remaining))?;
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
        sessions.advance_to(self.now()).map_err(|_| denied())?;
        if sessions.state(id) != Some(State::Ready) {
            return Err(denied());
        }
        Ok(())
    }

    fn info(&self) -> io::Result<Response> {
        Ok(Response::with_body(
            Status::Ok,
            MediaType::BinaryPlist,
            self.info_body()?,
        ))
    }

    fn info_body(&self) -> io::Result<Vec<u8>> {
        let body = self.pairing.info(&self.identity()?.txt())?;
        if !self.probe {
            return Ok(body);
        }
        // Screen senders want a display to draw on.
        let mut info: plist::Dictionary =
            plist::from_bytes(&body).map_err(|_| io::ErrorKind::InvalidData)?;
        let mut display = plist::Dictionary::new();
        for (key, value) in [
            ("widthPixels", 1920),
            ("heightPixels", 1080),
            ("maxFPS", 30),
            ("features", 14),
        ] {
            display.insert(key.into(), plist::Value::Integer(value.into()));
        }
        display.insert("uuid".into(), "e0ff8a27-6738-3d56-8a16-cc53aacee925".into());
        info.insert("displays".into(), plist::Value::Array(vec![display.into()]));
        let mut out = Vec::new();
        plist::Value::Dictionary(info)
            .to_writer_binary(&mut out)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(out)
    }
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
