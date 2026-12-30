//! Native PIN pairing over the `cidermill-airplay` receiver state machines.
//!
//! Each attempt splits in two. The session registry owns the [`NativeProvider`],
//! the transport owns the [`Requests`] half. Dropping the provider cancels the
//! attempt, so a request still in flight can no longer grant or open a channel.
//! By default nothing is persisted. Only explicit `with_trust` enables storage.
use std::{
    fmt, io,
    net::IpAddr,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::Poll,
    time::Duration,
};

use cidermill_airplay::{
    OsRng, Tlv8,
    cipher::EncryptedTransport,
    features::Features,
    pairing::SessionKeys,
    receiver::{
        PinAfterFailure, PinGate, PinStart, ReceiverConfig, ReceiverIdentity,
        pairing::{
            AccessoryIdentity, PairSetupServer, PairVerifyServer, PairingOutcome, refusal_reply,
        },
        resume,
    },
    tlv8::tag,
};

use super::{
    Decision, Provider,
    trust::{Attempt, Store},
};

/// Largest accepted request body. The biggest expected message, pair-setup M3,
/// carries a 384-byte key and a 64-byte proof.
pub const MAX_BODY: usize = 4096;

/// Time from pair-setup M1 to M5, after the PIN is typed. The provider's 5
/// seconds include our own SRP work, which a busy debug build can exceed.
const SETUP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a pairing request. The attempt is unaffected.
    UnsupportedPath,
    /// The attempt is denied.
    BodyTooLarge,
    /// Undecodable or out of order. The attempt is denied.
    Malformed,
    /// The attempt was cancelled or already decided.
    Closed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedPath => "unsupported pairing path",
            Self::BodyTooLarge => "pairing body too large",
            Self::Malformed => "malformed pairing request",
            Self::Closed => "pairing attempt closed",
        })
    }
}

impl std::error::Error for Error {}

/// A PIN for the local display. `Debug` hides it.
pub struct Pin(String);

impl Pin {
    pub fn digits(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Pin(<redacted>)")
    }
}

/// What the transport sends back. Pairing refusals are 200 with an error TLV.
pub struct Reply {
    pub status: u16,
    /// `application/octet-stream`, possibly empty.
    pub body: Vec<u8>,
    /// Show this PIN before sending the reply.
    pub pin: Option<Pin>,
    /// Successful setup spent the PIN. This does not grant media access.
    pub pin_consumed: bool,
    /// Send this reply in plaintext, then use the channel for all later bytes.
    /// Media still has to wait for the registry to reach `Ready`.
    pub channel: Option<EncryptedTransport>,
    /// Present with `channel`. A mirror stream key is derived from these.
    pub keys: Option<SessionKeys>,
    /// Present with `channel`: the identifier the sender proved.
    pub controller: Option<Vec<u8>>,
}

/// Senders that paired, by identifier and public key.
type Known = Arc<Mutex<Vec<(Vec<u8>, [u8; 32])>>>;

/// Forgets the oldest beyond this.
const MAX_KNOWN: usize = 16;

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .field("pin", &self.pin)
            .field("encrypts", &self.channel.is_some())
            .finish()
    }
}

/// Receiver-wide pairing identity, current PIN and guess limits. Every `now`
/// must share the registry's monotonic origin.
pub struct Pairing {
    identity: ReceiverIdentity,
    gate: Arc<PinGate>,
    clock: Arc<AtomicU64>,
    lifetime: Duration,
    short_pin: bool,
    known: Option<Known>,
    trust: Option<Store>,
}

impl Pairing {
    /// Draws a fresh identity. A grant expires `lifetime` after pairing completes.
    pub fn new(lifetime: Duration) -> Self {
        let clock = Arc::new(AtomicU64::new(0));
        let gate_clock = clock.clone();
        Self {
            identity: ReceiverIdentity::generate("openplayd", &mut OsRng),
            gate: Arc::new(
                PinGate::with_clock(Arc::new(move || {
                    Duration::from_nanos(gate_clock.load(Ordering::Relaxed))
                }))
                .with_setup_timeout(SETUP_TIMEOUT),
            ),
            clock,
            lifetime,
            short_pin: false,
            known: None,
            trust: None,
        }
    }

    /// Lets a paired sender verify again without a PIN until this process ends.
    /// Playing a video by URL takes more than one connection.
    #[cfg_attr(
        not(feature = "direct"),
        allow(dead_code, reason = "only direct playback uses it")
    )]
    pub fn with_memory(mut self) -> Self {
        if self.trust.is_none() {
            self.known = Some(Arc::default());
        }
        self
    }

    /// Use the protected identity and verified registrations instead of the
    /// ephemeral cache. Call before publishing identity or accepting senders.
    pub fn with_trust(mut self, store: Store) -> Self {
        let mut identity = store.identity();
        // The display label is runtime configuration, not a stored credential.
        identity.name = self.identity.name;
        identity.features = self.identity.features;
        identity.model = self.identity.model;
        identity.status_flags = self.identity.status_flags;
        self.identity = identity;
        self.known = None;
        self.trust = Some(store);
        self
    }

    /// Check for revocations by a separate operator process outside `poll`.
    pub fn refresh_trust(&self) -> Result<(), super::trust::Error> {
        self.trust.as_ref().map_or(Ok(()), Store::refresh)
    }

    #[cfg(feature = "discovery")]
    pub(crate) fn revocable(&self) -> bool {
        self.trust.is_some()
    }

    /// Uses four-digit PINs. The one Mac tested failed with six. Guess limits
    /// are unchanged, but each guess is 100 times likelier to be right.
    pub fn with_short_pin(mut self) -> Self {
        self.short_pin = true;
        self
    }

    /// Sets the feature word and model reported by [`Pairing::info`].
    pub fn describe(mut self, features: u64, model: &str) -> Self {
        self.identity.features = Features(features);
        self.identity.model = model.to_owned();
        // The provider adds the PIN and pairing-required bits itself.
        self.identity.status_flags = 0;
        self
    }

    /// The `GET /info` body as a binary plist. `txt` is the advertised record,
    /// so a sender sees the same claims on the network and on the connection.
    /// `displays` lists the screens a sender may draw on, if there are any.
    pub fn info(
        &self,
        txt: &[(&'static str, String)],
        displays: Option<plist::Value>,
    ) -> io::Result<Vec<u8>> {
        self.info_with_latency(txt, displays, None)
    }

    pub(crate) fn info_with_latency(
        &self,
        txt: &[(&'static str, String)],
        displays: Option<plist::Value>,
        latency: Option<u32>,
    ) -> io::Result<Vec<u8>> {
        let config = ReceiverConfig::builder(self.identity.clone(), 0)
            .resume(false)
            .build();
        let mut info = config.info_dictionary(&[], 0.0);
        // These describe a speaker, which this receiver is not.
        info.remove("initialVolume");
        info.remove("volumeControlType");
        if let Some(micros) = latency {
            let mut entry = plist::Dictionary::new();
            entry.insert("type".into(), 96.into());
            entry.insert("inputLatencyMicros".into(), 0.into());
            entry.insert("outputLatencyMicros".into(), micros.into());
            info.insert(
                "audioLatencies".into(),
                plist::Value::Array(vec![entry.into()]),
            );
        }
        let mut wire = Vec::new();
        for (key, value) in txt {
            let entry = format!("{key}={value}");
            wire.push(u8::try_from(entry.len()).map_err(io::Error::other)?);
            wire.extend_from_slice(entry.as_bytes());
        }
        info.insert("txtAirPlay".to_owned(), plist::Value::Data(wire));
        if let Some(displays) = displays {
            info.insert("displays".to_owned(), displays);
        }
        let mut body = Vec::new();
        plist::to_writer_binary(&mut body, &plist::Value::Dictionary(info))
            .map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(body)
    }

    #[cfg(feature = "discovery")]
    pub(crate) fn set_name(&mut self, name: &str) {
        self.identity.name = name.to_owned();
    }

    #[cfg(feature = "discovery")]
    pub(crate) fn name(&self) -> &str {
        &self.identity.name
    }

    /// The MAC-shaped identifier to advertise (`deviceid`).
    pub fn device_id(&self) -> &str {
        &self.identity.device_id
    }

    /// The identifier senders file this receiver under (`pi`).
    pub fn identifier(&self) -> &str {
        &self.identity.pairing_id
    }

    /// The Ed25519 public key to advertise (`pk`).
    pub fn public_key(&self) -> [u8; 32] {
        self.identity.public_key()
    }

    /// The PIN to display, or `None` once it is used, expired or locked.
    pub fn current_pin(&self, now: Duration) -> Option<Pin> {
        advance(&self.clock, now);
        self.gate.current_pin().map(Pin)
    }

    /// Starts one attempt. Failed guesses count against `source` across attempts.
    pub fn attempt(&self, source: IpAddr) -> (NativeProvider, Requests) {
        let setups = Setups {
            identity: self.identity.accessory(),
            gate: self.gate.clone(),
            source,
            short_pin: self.short_pin,
        };
        let slot = Arc::new(Mutex::new(Slot {
            decision: None,
            revoked: None,
            exchange: Some(Box::new(Exchange {
                setup: setups.next(),
                setups,
                verify: PairVerifyServer::new(self.identity.accessory()),
                controller: None,
                known: self.known.clone(),
                trust: self.trust.as_ref().map(Store::attempt),
            })),
        }));
        let requests = Requests {
            slot: slot.clone(),
            gate: self.gate.clone(),
            clock: self.clock.clone(),
            lifetime: self.lifetime,
        };
        (NativeProvider { slot }, requests)
    }
}

impl fmt::Debug for Pairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pairing").finish_non_exhaustive()
    }
}

fn advance(clock: &AtomicU64, now: Duration) {
    let nanos = u64::try_from(now.as_nanos()).unwrap_or(u64::MAX);
    clock.fetch_max(nanos, Ordering::Relaxed);
}

/// The exchange is absent while a request runs and for good once the attempt
/// is decided or cancelled. Dropping it frees the PIN for the next owner.
struct Slot {
    decision: Option<Decision>,
    revoked: Option<Arc<AtomicBool>>,
    exchange: Option<Box<Exchange>>,
}

impl Slot {
    fn revoked(&self) -> bool {
        self.revoked
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
    }
}

type SharedSlot = Arc<Mutex<Slot>>;

fn lock(slot: &SharedSlot) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The registry's half. Polling never waits for cryptography.
pub struct NativeProvider {
    slot: SharedSlot,
}

impl Provider for NativeProvider {
    fn poll(&mut self, _now: Duration) -> Poll<Decision> {
        let slot = lock(&self.slot);
        if slot.revoked() {
            return Poll::Ready(Decision::Denied);
        }
        slot.decision.map_or(Poll::Pending, Poll::Ready)
    }

    fn revoked(&self) -> bool {
        lock(&self.slot).revoked()
    }
}

impl Drop for NativeProvider {
    fn drop(&mut self) {
        let mut slot = lock(&self.slot);
        slot.decision = Some(Decision::Denied);
        slot.exchange = None;
    }
}

impl fmt::Debug for NativeProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeProvider").finish_non_exhaustive()
    }
}

/// The transport's half. `handle` does the cryptography, so call it off the
/// registry's thread if that thread must stay responsive.
pub struct Requests {
    slot: SharedSlot,
    gate: Arc<PinGate>,
    clock: Arc<AtomicU64>,
    lifetime: Duration,
}

impl fmt::Debug for Requests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Requests").finish_non_exhaustive()
    }
}

impl Requests {
    /// Answers one POST. Only a verified sender grants the attempt.
    pub fn handle(&mut self, path: &str, body: &[u8], now: Duration) -> Result<Reply, Error> {
        let route = Route::parse(path).ok_or(Error::UnsupportedPath)?;
        let mut exchange = lock(&self.slot).exchange.take().ok_or(Error::Closed)?;
        advance(&self.clock, now);
        // The host reads `current_pin`, so drop the gate's own notice queue.
        self.gate.take_notices();
        let result = exchange.answer(route, body);
        let decision = match &result {
            Ok((_, Progress::Pending)) => None,
            Ok((_, Progress::Verified(_))) => Some(Decision::Granted {
                expires_at: now.saturating_add(self.lifetime),
            }),
            Ok((_, Progress::Failed)) | Err(_) => Some(Decision::Denied),
        };

        let mut slot = lock(&self.slot);
        if slot.decision.is_some() {
            return Err(Error::Closed);
        }
        if let Ok((_, Progress::Verified(flag))) = &result {
            slot.revoked = flag.clone();
            if slot.revoked() {
                slot.decision = Some(Decision::Denied);
                return Err(Error::Closed);
            }
        }
        slot.decision = decision;
        if decision.is_none() {
            slot.exchange = Some(exchange);
        }
        result.map(|(reply, _)| reply)
    }
}

#[derive(Clone, Copy)]
enum Route {
    PinStart,
    Setup,
    Verify,
}

impl Route {
    fn parse(path: &str) -> Option<Self> {
        match path {
            "/pair-pin-start" => Some(Self::PinStart),
            "/pair-setup" => Some(Self::Setup),
            "/pair-verify" => Some(Self::Verify),
            _ => None,
        }
    }
}

enum Progress {
    Pending,
    Verified(Option<Arc<AtomicBool>>),
    Failed,
}

/// Builds pair-setup servers. The provider draws six digits unless it is given
/// a PIN, which it then also reuses to replace a wrongly guessed one. So a short
/// PIN is random per server, and showing it calls for the next server.
struct Setups {
    identity: AccessoryIdentity,
    gate: Arc<PinGate>,
    source: IpAddr,
    short_pin: bool,
}

impl Setups {
    fn next(&self) -> PairSetupServer {
        let pin = self.short_pin.then(short_pin).flatten();
        let mut setup =
            PairSetupServer::with_gate(self.identity.clone(), false, pin, self.gate.clone());
        setup.set_source(self.source);
        setup
    }
}

/// Four random digits from a throwaway gate. The real gate keeps the limits.
fn short_pin() -> Option<String> {
    let source = IpAddr::from([0, 0, 0, 0]);
    match PinGate::new().pin_start_short_from(source, None, &mut OsRng) {
        PinStart::Show(pin) => Some(pin),
        _ => None,
    }
}

struct Exchange {
    setup: PairSetupServer,
    setups: Setups,
    verify: PairVerifyServer,
    /// The sender paired on this attempt, by identifier and public key.
    controller: Option<(Vec<u8>, [u8; 32])>,
    /// Those of earlier attempts, if they are remembered.
    known: Option<Known>,
    trust: Option<Attempt>,
}

impl Exchange {
    fn answer(&mut self, route: Route, body: &[u8]) -> Result<(Reply, Progress), Error> {
        if body.len() > MAX_BODY {
            return Err(Error::BodyTooLarge);
        }
        let outcome = match route {
            Route::PinStart => return Ok((self.start_pin(), Progress::Pending)),
            Route::Setup => self.setup.handle(&decode(body)?, &mut OsRng),
            Route::Verify => {
                let message = decode(body)?;
                if message.get(tag::PUBLIC_KEY).is_some_and(low_order) {
                    return Err(Error::Malformed);
                }
                if resume::is_resume_request(&message) {
                    // A resumed session would skip this attempt's decision.
                    Ok(resume::refusal())
                } else {
                    let earlier = self
                        .known
                        .as_ref()
                        .map(|known| known.lock().unwrap_or_else(PoisonError::into_inner).clone());
                    let controllers: Vec<_> = self
                        .controller
                        .iter()
                        .chain(earlier.iter().flatten())
                        .collect();
                    self.verify.handle(&message, &mut OsRng, &|id| {
                        if let Some(trust) = &self.trust {
                            return trust.lookup(id);
                        }
                        controllers
                            .iter()
                            .find(|(known, _)| known == id)
                            .map(|(_, key)| *key)
                    })
                }
            }
        };
        // Provider errors stay here so their text cannot reach a log.
        self.resolve(outcome.map_err(|_| Error::Malformed)?)
    }

    fn start_pin(&mut self) -> Reply {
        let fresh = self.setups.gate.current_pin().is_none();
        let started = self.setup.start_pin(&mut OsRng);
        // Showing the current PIN again must not disturb a setup in progress.
        if fresh && matches!(started, PinStart::Show(_)) {
            self.setup = self.setups.next();
        }
        match started {
            PinStart::Show(pin) => Reply {
                pin: Some(Pin(pin)),
                ..reply(200, None)
            },
            PinStart::Refused(refusal) => reply(503, Some(refusal_reply(2, refusal))),
            _ => reply(200, None),
        }
    }

    fn resolve(&mut self, outcome: PairingOutcome) -> Result<(Reply, Progress), Error> {
        Ok(match outcome {
            PairingOutcome::Reply(body) => (reply(200, Some(body)), Progress::Pending),
            PairingOutcome::ShowPin { reply: body, pin } => {
                self.setup = self.setups.next();
                (
                    Reply {
                        pin: Some(Pin(pin)),
                        ..reply(200, Some(body))
                    },
                    Progress::Pending,
                )
            }
            PairingOutcome::Paired {
                reply: body,
                controller,
                controller_key,
            } => {
                let paired = Reply {
                    pin_consumed: true,
                    ..reply(200, Some(body))
                };
                if let Some(trust) = &self.trust {
                    // M5 proved possession. Do not release the provider's M6
                    // acknowledgment before the private commit has succeeded.
                    trust
                        .enroll(controller, controller_key)
                        .map_err(|_| Error::Closed)?;
                    return Ok((paired, Progress::Pending));
                }
                if let Some(known) = &self.known {
                    let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
                    known.retain(|(id, _)| *id != controller);
                    if known.len() == MAX_KNOWN {
                        known.remove(0);
                    }
                    known.push((controller.clone(), controller_key));
                }
                self.controller = Some((controller, controller_key));
                (paired, Progress::Pending)
            }
            PairingOutcome::Encrypt {
                reply: body,
                keys,
                controller: Some(controller),
            } => {
                let revoked = self
                    .trust
                    .as_ref()
                    .map(|t| t.grant(&controller))
                    .transpose()
                    .map_err(|_| Error::Closed)?;
                (
                    Reply {
                        channel: Some(EncryptedTransport::new(&keys)),
                        keys: Some(*keys),
                        controller: Some(controller),
                        ..reply(200, Some(body))
                    },
                    Progress::Verified(revoked),
                )
            }
            PairingOutcome::Failed { reply: body, pin } => (
                Reply {
                    pin: match pin {
                        PinAfterFailure::Replaced(pin) => Some(Pin(pin)),
                        _ => None,
                    },
                    ..reply(200, Some(body))
                },
                Progress::Failed,
            ),
            // Anonymous transient keys or an outcome added by a later release.
            _ => return Err(Error::Malformed),
        })
    }
}

/// Whether an X25519 key forces a predictable shared secret. Every clamped
/// scalar maps such a key to zero, so any fixed scalar detects it.
fn low_order(key: &[u8]) -> bool {
    <[u8; 32]>::try_from(key).is_ok_and(|key| x25519_dalek::x25519([1; 32], key) == [0; 32])
}

fn decode(body: &[u8]) -> Result<Tlv8, Error> {
    Tlv8::decode(body).map_err(|_| Error::Malformed)
}

fn reply(status: u16, body: Option<Tlv8>) -> Reply {
    Reply {
        status,
        body: body.map_or_else(Vec::new, |tlv| tlv.encode()),
        pin: None,
        pin_consumed: false,
        channel: None,
        keys: None,
        controller: None,
    }
}
