//! Native admission: joins the bounded wire contract, the pairing provider and
//! the session registry. Media routes exist only with [`Receiver::with_mirroring`].
use crate::{
    auth::native::{NativeProvider, Pairing, Requests},
    control::native::{Decoder, MediaType, Reject, Request, Response, Route, Status},
    discovery::native::{FEATURES, MODEL, NativeIdentity},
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
/// Longest single wait on an authorized connection. A failed video worker closes
/// the socket, and Windows may not wake a read that is already blocked.
const CLOSE_POLL: Duration = Duration::from_secs(1);

/// One pairing identity shared by every connection of this process.
pub struct Receiver {
    pairing: Pairing,
    origin: Instant,
    auth_timeout: Duration,
    grant_lifetime: Duration,
    show_pin: Box<dyn Fn(&str) + Send + Sync>,
    #[cfg(feature = "mirroring")]
    mirror: Option<crate::mirror::Outputs>,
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
            #[cfg(feature = "mirroring")]
            mirror: None,
        }
    }

    /// Lets a paired sender start screen video, and sound if that has an output.
    /// Experimental. Advertises exactly those, and shortens PINs.
    #[cfg(feature = "mirroring")]
    pub fn with_mirroring(mut self, outputs: crate::mirror::Outputs) -> Self {
        let features = mirror_features(&outputs);
        self.pairing = self.pairing.describe(features, MODEL).with_short_pin();
        self.mirror = Some(outputs);
        self
    }

    /// The public identity to advertise.
    pub fn identity(&self) -> io::Result<NativeIdentity> {
        let identity = NativeIdentity::new(
            self.pairing.device_id(),
            self.pairing.identifier(),
            self.pairing.public_key(),
        )?;
        #[cfg(feature = "mirroring")]
        if let Some(outputs) = &self.mirror {
            return Ok(identity.claiming(mirror_features(outputs)));
        }
        Ok(identity)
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
        match self.authorize(control, requests, &mut sessions, &id)? {
            Some((socket, channel, keys)) => {
                self.authorized(socket, channel, keys, &mut sessions, &id)
            }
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

    /// Keeps an authorized control channel open. Without mirroring only `/info`
    /// has a handler. Every return path drops the mirror session.
    fn authorized(
        &self,
        mut socket: TcpStream,
        mut channel: EncryptedTransport,
        #[cfg_attr(not(feature = "mirroring"), expect(unused_variables))] keys: SessionKeys,
        sessions: &mut Sessions,
        id: &SessionId,
    ) -> io::Result<()> {
        let expiry = self.now() + self.grant_lifetime;
        #[cfg(not(feature = "mirroring"))]
        let mut decoder = Decoder::default();
        #[cfg(feature = "mirroring")]
        let (mut decoder, mut mirror) = match &self.mirror {
            Some(outputs) => (
                Decoder::mirroring(),
                Some(crate::mirror::Session::new(
                    socket.try_clone()?,
                    keys,
                    outputs,
                )),
            ),
            None => (Decoder::default(), None),
        };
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
                        #[cfg(feature = "mirroring")]
                        Ok(Some(request)) if mirror.is_some() => {
                            // Media must not start on a grant that just ended.
                            self.check_grant(sessions, id)?;
                            let handled = mirror.as_mut().map(|m| m.handle(&request));
                            match handled.unwrap_or(Err(Status::NotImplemented)) {
                                Ok(response) => (response, Some(request.cseq), false),
                                Err(status) => (Response::empty(status), Some(request.cseq), true),
                            }
                        }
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
            socket.set_read_timeout(Some(remaining.min(CLOSE_POLL)))?;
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
        #[cfg(feature = "mirroring")]
        let displays = self.mirror.as_ref().map(|_| crate::mirror::displays());
        #[cfg(not(feature = "mirroring"))]
        let displays = None;
        let body = self.pairing.info(&self.identity()?.txt(), displays)?;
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
