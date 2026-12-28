//! Simulated T8 pairing. The provider crate's sender half is the peer, so this
//! shows self-consistency, not interoperability with a physical sender.
use cidermill_airplay::{
    OsRng, Tlv8,
    cipher::EncryptedTransport,
    pairing::{HapCredentials, PairSetup, PairSetupStep, PairVerify, SessionKeys},
    pairing::{SetupMode, SetupSecrets, Step},
    tlv8::tag,
};
use openplayd::{
    auth::native::{Error, MAX_BODY, NativeProvider, Pairing, Reply, Requests},
    session::{Command::*, ConnectionId, Phase, Registry, SessionId, Shutdown, State},
};
use std::{
    cell::RefCell,
    io,
    net::{IpAddr, Ipv4Addr},
    rc::Rc,
    sync::Mutex,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(30);
const LIFETIME: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_nanos(1);
const START: Duration = Duration::ZERO;

#[derive(Clone, Default)]
struct Record(Rc<RefCell<Vec<Phase>>>);

impl Shutdown for Record {
    fn run(&mut self, phase: Phase) -> io::Result<()> {
        self.0.borrow_mut().push(phase);
        Ok(())
    }
}

impl Record {
    fn assert_cleaned_once(&self) {
        use Phase::*;
        let expected = [CancelReaders, UnblockWrites, StopOutput, JoinWorkers];
        assert_eq!(*self.0.borrow(), expected);
    }
}

type Sessions = Registry<NativeProvider, Record>;

/// One admitted owner and the transport's half of its attempt.
struct Owner {
    id: SessionId,
    requests: Requests,
    record: Record,
}

fn admit(sessions: &mut Sessions, pairing: &Pairing, connection: u64) -> Owner {
    let source = IpAddr::V4(Ipv4Addr::new(192, 0, 2, connection as u8));
    let (provider, requests) = pairing.attempt(source);
    let record = Record::default();
    let id = sessions
        .connect(ConnectionId(connection), provider, record.clone())
        .unwrap();
    sessions.step(&id, Authorize).unwrap();
    Owner {
        id,
        requests,
        record,
    }
}

fn setup() -> (Pairing, Sessions) {
    (Pairing::new(LIFETIME), Sessions::new(2, TIMEOUT))
}

fn message(reply: &Reply) -> Tlv8 {
    assert_eq!(reply.status, 200);
    Tlv8::decode(&reply.body).unwrap()
}

fn error_code(reply: &Reply) -> Option<u8> {
    message(reply).get_byte(tag::ERROR)
}

fn show_pin(requests: &mut Requests, now: Duration) -> String {
    let reply = requests.handle("/pair-pin-start", &[], now).unwrap();
    assert_eq!((reply.status, reply.body.len()), (200, 0));
    reply.pin.expect("a PIN to show").digits().to_owned()
}

fn wrong(pin: &str) -> String {
    let first = if pin.starts_with('0') { "1" } else { "0" };
    format!("{first}{}", &pin[1..])
}

/// Runs pair-setup and returns what the sender would store.
fn pair(requests: &mut Requests, pin: &str, now: Duration) -> HapCredentials {
    let mut sender = PairSetup::new(SetupMode::Pin, &mut OsRng);
    sender.set_pin(pin);
    let mut body = sender.start().unwrap().encode();
    loop {
        let reply = requests.handle("/pair-setup", &body, now).unwrap();
        assert!(reply.channel.is_none(), "pair-setup alone opens no channel");
        match sender.handle(&message(&reply)).unwrap() {
            PairSetupStep::Send(next) => body = next.encode(),
            PairSetupStep::Done(SetupSecrets::Paired(credentials)) => return credentials,
            step => panic!("unexpected {step:?}"),
        }
    }
}

/// Runs pair-verify up to the receiver's final answer.
fn verify(
    requests: &mut Requests,
    credentials: &HapCredentials,
    now: Duration,
) -> (PairVerify, Reply) {
    let mut sender = PairVerify::with_credentials(credentials, &mut OsRng).unwrap();
    let m1 = sender.start().unwrap().encode();
    let m2 = requests.handle("/pair-verify", &m1, now).unwrap();
    let Step::Send(m3) = sender.handle(&message(&m2)).unwrap() else {
        panic!("the sender must still prove itself");
    };
    let m4 = requests.handle("/pair-verify", &m3.encode(), now).unwrap();
    (sender, m4)
}

fn complete(requests: &mut Requests, now: Duration) -> (SessionKeys, Reply) {
    let pin = show_pin(requests, now);
    let credentials = pair(requests, &pin, now);
    let (mut sender, m4) = verify(requests, &credentials, now);
    let Step::Done(keys) = sender.handle(&message(&m4)).unwrap() else {
        panic!("pair-verify must finish");
    };
    (keys, m4)
}

#[test]
fn completion_just_before_the_deadline_grants_and_at_it_does_not() {
    for (at, granted) in [(TIMEOUT - TICK, true), (TIMEOUT, false)] {
        let (pairing, mut sessions) = setup();
        let mut owner = admit(&mut sessions, &pairing, 1);
        let pin = show_pin(&mut owner.requests, START);
        let credentials = pair(&mut owner.requests, &pin, START);
        sessions.advance_to(START).unwrap();
        // Pair-setup only exchanges long-term keys. It is not a session proof.
        assert_eq!(sessions.state(&owner.id), Some(State::Authorizing));

        let (mut sender, m4) = verify(&mut owner.requests, &credentials, at);
        assert!(matches!(sender.handle(&message(&m4)), Ok(Step::Done(_))));
        sessions.advance_to(at).unwrap();
        assert_eq!(sessions.pop_effect(&owner.id), None);
        if granted {
            assert_eq!(sessions.state(&owner.id), Some(State::Ready));
            assert!(owner.record.0.borrow().is_empty());
        } else {
            assert_eq!(sessions.state(&owner.id), None);
            owner.record.assert_cleaned_once();
        }
    }
}

#[test]
fn grant_lifetime_runs_from_completion_and_expires_while_paused() {
    let (pairing, mut sessions) = setup();
    let mut owner = admit(&mut sessions, &pairing, 1);
    let done = Duration::from_secs(5);
    complete(&mut owner.requests, done);
    sessions.advance_to(done).unwrap();
    sessions.step(&owner.id, Start).unwrap();
    sessions.step(&owner.id, Pause).unwrap();
    sessions.advance_to(done + LIFETIME - TICK).unwrap();
    assert_eq!(sessions.state(&owner.id), Some(State::Paused));
    sessions.advance_to(done + LIFETIME).unwrap();
    assert_eq!(sessions.state(&owner.id), None);
    assert_eq!(sessions.pop_effect(&owner.id), None);
    owner.record.assert_cleaned_once();
}

#[test]
fn wrong_pin_denies_only_that_attempt_and_replaces_the_pin() {
    let (pairing, sessions) = setup();
    replaces_a_wrong_pin(pairing, sessions, 6);
    let (pairing, sessions) = setup();
    replaces_a_wrong_pin(pairing.with_short_pin(), sessions, 4);
}

fn replaces_a_wrong_pin(pairing: Pairing, mut sessions: Sessions, digits: usize) {
    let mut owner = admit(&mut sessions, &pairing, 1);
    let mut other = admit(&mut sessions, &pairing, 2);
    let pin = show_pin(&mut owner.requests, START);

    let mut sender = PairSetup::new(SetupMode::Pin, &mut OsRng);
    sender.set_pin(wrong(&pin));
    let m1 = sender.start().unwrap().encode();
    let m2 = owner.requests.handle("/pair-setup", &m1, START).unwrap();
    let PairSetupStep::Send(m3) = sender.handle(&message(&m2)).unwrap() else {
        panic!("the sender must offer a proof");
    };
    let m4 = owner
        .requests
        .handle("/pair-setup", &m3.encode(), START)
        .unwrap();
    assert_eq!(error_code(&m4), Some(2));
    let replacement = m4.pin.unwrap().digits().to_owned();
    assert_ne!(replacement, pin);
    assert_eq!((pin.len(), replacement.len()), (digits, digits));
    // One guess per connection. A correct retry needs a new attempt.
    assert_eq!(
        owner
            .requests
            .handle("/pair-setup", &m1, START)
            .unwrap_err(),
        Error::Closed
    );
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&owner.id), None);
    owner.record.assert_cleaned_once();
    assert_eq!(sessions.state(&other.id), Some(State::Authorizing));

    let credentials = pair(&mut other.requests, &replacement, START);
    verify(&mut other.requests, &credentials, START);
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&other.id), Some(State::Ready));
}

#[test]
fn repeated_guesses_stay_limited_across_reconnects() {
    let pairing = Pairing::new(LIFETIME);
    let source = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 9));
    let mut refused = None;
    for _ in 0..8 {
        let (_provider, mut requests) = pairing.attempt(source);
        // Another host may still pair, so read the PIN without spending a guess.
        let mut sender = PairSetup::new(SetupMode::Pin, &mut OsRng);
        sender.set_pin("not a PIN");
        let m1 = sender.start().unwrap().encode();
        let mut m2 = requests.handle("/pair-setup", &m1, START).unwrap();
        if m2.pin.is_some() {
            m2 = requests.handle("/pair-setup", &m1, START).unwrap();
        }
        if let Some(code) = error_code(&m2) {
            refused = Some(code);
            break;
        }
        let PairSetupStep::Send(m3) = sender.handle(&message(&m2)).unwrap() else {
            panic!("the sender must offer a proof");
        };
        requests.handle("/pair-setup", &m3.encode(), START).unwrap();
    }
    assert_eq!(refused, Some(3), "expected the HAP backoff error");
}

#[test]
fn cancellation_closes_the_request_half_and_frees_the_next_owner() {
    let (pairing, mut sessions) = setup();
    let mut owner = admit(&mut sessions, &pairing, 1);
    let mut other = admit(&mut sessions, &pairing, 2);
    let pin = show_pin(&mut owner.requests, START);
    let m1 = PairSetup::new(SetupMode::Pin, &mut OsRng)
        .start()
        .unwrap()
        .encode();
    let m2 = owner.requests.handle("/pair-setup", &m1, START).unwrap();
    assert_eq!(error_code(&m2), None);
    let busy = other.requests.handle("/pair-setup", &m1, START).unwrap();
    assert_eq!(error_code(&busy), Some(7), "one PIN entry at a time");

    sessions.step(&owner.id, Eof).unwrap();
    sessions.step(&owner.id, Stop).unwrap();
    owner.record.assert_cleaned_once();
    // Cancelling alone frees the PIN, before any late request arrives.
    let credentials = pair(&mut other.requests, &pin, START);
    verify(&mut other.requests, &credentials, START);
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&other.id), Some(State::Ready));
    // The transport still holds its half, but the attempt is gone.
    for path in ["/pair-pin-start", "/pair-setup", "/pair-verify"] {
        assert_eq!(
            owner.requests.handle(path, &m1, START).unwrap_err(),
            Error::Closed
        );
    }
}

#[test]
fn two_owners_never_share_a_grant_or_trust() {
    let (pairing, mut sessions) = setup();
    let mut a = admit(&mut sessions, &pairing, 1);
    let mut b = admit(&mut sessions, &pairing, 2);
    let pin = show_pin(&mut a.requests, START);
    let credentials = pair(&mut a.requests, &pin, START);

    // A's stored credential means nothing on B's connection.
    let (mut sender, m4) = verify(&mut b.requests, &credentials, START);
    assert_eq!(error_code(&m4), Some(2));
    assert!(m4.channel.is_none());
    assert!(sender.handle(&message(&m4)).is_err());
    // Knowing A's identifier without its key is not enough on A's connection.
    let mut forged = credentials.clone();
    forged.client_secret = [7; 32];
    let (_, refused) = verify(&mut a.requests, &forged, START);
    assert_eq!(error_code(&refused), Some(2));
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&a.id), Some(State::Authorizing));

    verify(&mut a.requests, &credentials, START);
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&a.id), Some(State::Ready));
    assert_eq!(sessions.state(&b.id), Some(State::Authorizing));

    complete(&mut b.requests, START);
    sessions.step(&a.id, Stop).unwrap();
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&b.id), Some(State::Ready));
    a.record.assert_cleaned_once();
    assert!(b.record.0.borrow().is_empty());
}

#[test]
fn reconnect_with_a_reused_number_needs_a_fresh_pairing() {
    let (pairing, mut sessions) = setup();
    let mut old = admit(&mut sessions, &pairing, 1);
    let pin = show_pin(&mut old.requests, START);
    let credentials = pair(&mut old.requests, &pin, START);
    sessions.step(&old.id, Eof).unwrap();

    let mut new = admit(&mut sessions, &pairing, 1);
    // The old connection's last request arrives late.
    let late = PairVerify::with_credentials(&credentials, &mut OsRng)
        .unwrap()
        .start()
        .unwrap()
        .encode();
    assert_eq!(
        old.requests
            .handle("/pair-verify", &late, START)
            .unwrap_err(),
        Error::Closed
    );
    let (_, m4) = verify(&mut new.requests, &credentials, START);
    assert_eq!(error_code(&m4), Some(2), "trust ended with the old session");
    // Neither does a session resume shortcut the decision.
    let mut resume = Tlv8::new();
    resume.push_byte(tag::STATE, 1).push_byte(tag::METHOD, 6);
    let refused = new
        .requests
        .handle("/pair-verify", &resume.encode(), START)
        .unwrap();
    assert_eq!(error_code(&refused), Some(2));
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&new.id), Some(State::Authorizing));
    old.record.assert_cleaned_once();

    complete(&mut new.requests, START);
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&new.id), Some(State::Ready));
}

#[test]
fn completed_channel_carries_both_directions_and_ends_plaintext() {
    let pairing = Pairing::new(LIFETIME);
    let (_provider, mut requests) = pairing.attempt(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let (keys, reply) = complete(&mut requests, START);
    let mut sender = EncryptedTransport::new(&keys);
    let mut receiver = reply.channel.unwrap();
    receiver.push(&sender.seal(b"request").unwrap());
    assert_eq!(receiver.open_next().unwrap().unwrap(), b"request");
    sender.push(&receiver.seal(b"response").unwrap());
    assert_eq!(sender.open_next().unwrap().unwrap(), b"response");
    assert_eq!(
        requests.handle("/pair-verify", &[], START).unwrap_err(),
        Error::Closed
    );
}

#[test]
fn unsupported_and_invalid_requests_never_grant() {
    let transient = PairSetup::new(SetupMode::Transient, &mut OsRng)
        .start()
        .unwrap()
        .encode();
    let mut proof_first = Tlv8::new();
    proof_first.push_byte(tag::STATE, 3);
    let proof_first = proof_first.encode();

    let (pairing, mut sessions) = setup();
    let mut owner = admit(&mut sessions, &pairing, 1);
    // Routing mistakes and protected-content setup leave the attempt alone.
    for path in ["/fp-setup", "/auth-setup", "/pair-setup-pin", "/info", ""] {
        assert_eq!(
            owner.requests.handle(path, &[], START).unwrap_err(),
            Error::UnsupportedPath
        );
    }
    // The fixed, publicly known transient code is not an authorization.
    let reply = owner
        .requests
        .handle("/pair-setup", &transient, START)
        .unwrap();
    assert_eq!(error_code(&reply), Some(6));
    // An exactly sized body is handled.
    let reply = owner
        .requests
        .handle("/pair-pin-start", &[0; MAX_BODY], START)
        .unwrap();
    assert_eq!(reply.status, 200);
    sessions.advance_to(START).unwrap();
    assert_eq!(sessions.state(&owner.id), Some(State::Authorizing));
    sessions.step(&owner.id, Stop).unwrap();

    let oversized = [0; MAX_BODY + 1];
    for (path, body, error) in [
        ("/pair-pin-start", &oversized[..], Error::BodyTooLarge),
        ("/pair-setup", &oversized, Error::BodyTooLarge),
        ("/pair-setup", b"", Error::Malformed),
        ("/pair-setup", b"\x06", Error::Malformed),
        ("/pair-setup", &proof_first, Error::Malformed),
        ("/pair-verify", &proof_first, Error::Malformed),
        ("/pair-verify", b"\x06\x01\x01", Error::Malformed),
    ] {
        let mut owner = admit(&mut sessions, &pairing, 1);
        assert_eq!(owner.requests.handle(path, body, START).unwrap_err(), error);
        sessions.advance_to(START).unwrap();
        assert_eq!(sessions.state(&owner.id), None);
        owner.record.assert_cleaned_once();
    }
}

#[test]
fn displayed_pin_tracks_what_a_sender_must_type() {
    let pairing = Pairing::new(LIFETIME);
    let shown = |now| Some(pairing.current_pin(now)?.digits().to_owned());
    let (_provider, mut requests) = pairing.attempt(IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_eq!(shown(START), None);
    let pin = show_pin(&mut requests, START);
    assert_eq!(shown(START), Some(pin.clone()));
    pair(&mut requests, &pin, START);
    assert_eq!(shown(START), None, "a PIN pairs one sender");

    show_pin(&mut requests, START);
    let expiry = Duration::from_secs(5 * 60);
    assert!(shown(expiry - TICK).is_some());
    assert_eq!(shown(expiry), None);
}

static LOGGED: Mutex<String> = Mutex::new(String::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }
    fn log(&self, record: &log::Record<'_>) {
        LOGGED.lock().unwrap().push_str(&format!("{record:?}\n"));
    }
    fn flush(&self) {}
}

#[test]
fn no_pin_or_key_reaches_logs_or_debug_output() {
    log::set_logger(&Capture).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    log::trace!("capture works");

    let pairing = Pairing::new(LIFETIME);
    let (provider, mut requests) = pairing.attempt(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let prompt = requests.handle("/pair-pin-start", &[], START).unwrap();
    let pin = prompt.pin.as_ref().unwrap().digits().to_owned();
    let mut seen = format!("{pairing:?}{provider:?}{requests:?}{prompt:?}{prompt:#?}");
    let credentials = pair(&mut requests, &pin, START);
    seen += &format!("{pairing:?}{provider:?}{requests:?}");
    let (mut sender, m4) = verify(&mut requests, &credentials, START);
    let Step::Done(keys) = sender.handle(&message(&m4)).unwrap() else {
        panic!("pair-verify must finish");
    };
    seen += &format!("{pairing:#?}{provider:#?}{requests:#?}{m4:?}{m4:#?}");
    // A wrong guess takes the failure path, including its replacement PIN.
    let (_provider, mut requests) = pairing.attempt(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let second = show_pin(&mut requests, START);
    let mut guess = PairSetup::new(SetupMode::Pin, &mut OsRng);
    guess.set_pin(wrong(&second));
    let m1 = guess.start().unwrap().encode();
    let m2 = requests.handle("/pair-setup", &m1, START).unwrap();
    let PairSetupStep::Send(m3) = guess.handle(&message(&m2)).unwrap() else {
        panic!("the sender must offer a proof");
    };
    let failed = requests.handle("/pair-setup", &m3.encode(), START).unwrap();
    let third = failed.pin.as_ref().unwrap().digits().to_owned();
    let error = requests.handle("/pair-setup", &m1, START).unwrap_err();
    seen += &format!("{failed:?}{requests:?}{error:?}{error}");

    let logged = LOGGED.lock().unwrap().clone();
    assert!(logged.contains("capture works"));
    seen += &logged;
    for pin in [&pin, &second, &third] {
        assert!(!seen.contains(pin.as_str()), "a PIN leaked");
    }
    for key in [
        &credentials.client_secret[..],
        &keys.shared_secret,
        &keys.read_key,
        &keys.write_key,
        &credentials.client_id,
    ] {
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let list = format!("{key:?}");
        let text = String::from_utf8_lossy(key);
        assert!(!seen.to_lowercase().contains(&hex), "a key leaked as hex");
        assert!(
            !seen.contains(list.trim_matches(['[', ']'])),
            "a key leaked"
        );
        assert!(!seen.contains(&*text), "raw identifying bytes leaked");
    }
}

#[cfg(unix)]
#[path = "fixtures/trust.rs"]
mod fixture;
#[path = "../src/auth/cli.rs"]
mod trust_cli;
#[cfg(unix)]
mod persistent {
    use super::*;
    use fixture::{Private, Vault};
    use openplayd::auth::trust::Store;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    #[test]
    fn verified_setup_never_acknowledges_an_uncommitted_registration() {
        use cidermill_airplay::rand_core::Rng;
        let dir = Private::new();
        let vault = Vault::default();
        let store = Store::open(&dir.0, &vault).unwrap();
        let pairing = Pairing::new(LIFETIME).with_trust(store.clone());
        let mut sessions = Sessions::new(2, TIMEOUT);
        let mut owner = admit(&mut sessions, &pairing, 1);
        let pin = show_pin(&mut owner.requests, START);
        let original = pair(&mut owner.requests, &pin, START);
        let file = dir.0.join("pairings.json");
        let permissions = fs::metadata(&file).unwrap().permissions();

        // All three senders know the PIN and complete the provider's M5.
        // None may get M6 or a grant when durable enrollment is refused.
        for case in ["conflict", "stale", "unsafe"] {
            let mut other = admit(&mut sessions, &pairing, 2);
            let pin = show_pin(&mut other.requests, START);
            let id = if case == "conflict" {
                original.client_id.clone()
            } else {
                b"trust-canary".to_vec()
            };
            let (mut ephemeral, mut seed) = ([0; 32], [0; 32]);
            OsRng.fill_bytes(&mut ephemeral);
            OsRng.fill_bytes(&mut seed);
            let mut sender = PairSetup::with_identity(SetupMode::Pin, id, ephemeral, seed);
            sender.set_pin(&pin);
            let mut body = sender.start().unwrap();
            for _ in 0..2 {
                let reply = other
                    .requests
                    .handle("/pair-setup", &body.encode(), START)
                    .unwrap();
                let PairSetupStep::Send(next) = sender.handle(&message(&reply)).unwrap() else {
                    panic!("incomplete synthetic setup");
                };
                body = next;
            }
            if case == "stale" {
                store.forget_all().unwrap();
            }
            if case == "unsafe" {
                fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
            }
            let before = fs::read(&file).unwrap();
            let error = other
                .requests
                .handle("/pair-setup", &body.encode(), START)
                .unwrap_err();
            assert_eq!(error, Error::Closed);
            assert!(fs::read(&file).unwrap() == before);
            let diagnostic = format!("{pairing:?}{error:?}{error}{:?}", other.requests);
            assert!(!diagnostic.contains("trust-canary") && !diagnostic.contains(&pin));
            sessions.advance_to(START).unwrap();
            other.record.assert_cleaned_once();
            fs::set_permissions(&file, permissions.clone()).unwrap();
            if case == "conflict" {
                assert!(
                    verify(&mut owner.requests, &original, START)
                        .1
                        .channel
                        .is_some()
                );
            }
        }
        assert!(
            Store::existing(&dir.0, &vault)
                .unwrap()
                .list()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn private_restart_never_regenerates_missing_credentials_or_resets_damage() {
        let dir = Private::new();
        let vault = Vault::default();
        let file = dir.0.join("pairings.json");
        let open = || Store::open(&dir.0, &vault);
        drop(open().unwrap());
        assert_eq!(fs::metadata(&dir.0).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        let before = fs::read(&file).unwrap();
        assert!(Store::open(&dir.0, &Vault::default()).is_err());
        drop(open().unwrap());
        for path in [&file, &dir.0] {
            let mode = fs::metadata(path).unwrap().permissions();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(open().is_err());
            fs::set_permissions(path, mode).unwrap();
        }
        assert_eq!(before, fs::read(&file).unwrap());
        fs::write(&file, b"{damaged").unwrap();
        assert!(open().is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{damaged");
        fs::remove_file(&file).unwrap();
        assert!(open().is_err());
    }

    #[test]
    fn restart_requires_fresh_proof_and_revocation_cancels_live_and_late_grants() {
        let dir = Private::new();
        let vault = Vault::default();
        let open = || Store::open(&dir.0, &vault).unwrap();
        let receiver = |store| Pairing::new(LIFETIME).with_trust(store).with_memory();
        let (first, second, identity, key, old_keys) = {
            let store = open();
            let pairing = receiver(store.clone());
            let mut sessions = Sessions::new(2, TIMEOUT);
            let mut a = admit(&mut sessions, &pairing, 1);
            let mut b = admit(&mut sessions, &pairing, 2);
            let pin = show_pin(&mut a.requests, START);
            let first = pair(&mut a.requests, &pin, START);
            let (_, reply) = verify(&mut a.requests, &first, START);
            let pin = show_pin(&mut b.requests, START);
            let second = pair(&mut b.requests, &pin, START);
            assert_eq!(store.list().unwrap().len(), 2);
            (
                first,
                second,
                pairing.identifier().to_owned(),
                pairing.public_key(),
                reply.keys.unwrap(),
            )
        };
        let store = open();
        let pairing = receiver(store.clone());
        assert!(pairing.identifier() == identity && pairing.public_key() == key);
        let mut sessions = Sessions::new(3, TIMEOUT);
        let mut a = admit(&mut sessions, &pairing, 1);
        let mut b = admit(&mut sessions, &pairing, 2);
        let mut late = admit(&mut sessions, &pairing, 3);
        sessions.advance_to(START).unwrap();
        assert_eq!(sessions.state(&a.id), Some(State::Authorizing));
        let mut forged = first.clone();
        forged.client_secret = [7; 32];
        let (_, refused) = verify(&mut a.requests, &forged, START);
        assert!(refused.channel.is_none());
        let (_, reply) = verify(&mut a.requests, &first, START);
        assert!(reply.keys.unwrap().read_key != old_keys.read_key);
        verify(&mut b.requests, &second, START);
        sessions.advance_to(START).unwrap();
        sessions.step(&a.id, Start).unwrap();
        sessions.step(&b.id, Start).unwrap();
        verify(&mut late.requests, &first, START);
        let handles = store.list().unwrap();
        let mut display = Vec::new();
        trust_cli::run(&store, "--list-pairings", None, &mut display).unwrap();
        assert!(display == format!("{}\n{}\n", handles[0], handles[1]).as_bytes());
        trust_cli::run(&store, "--forget-pairing", Some(&handles[0]), &mut display).unwrap();
        sessions.advance_to(TICK).unwrap();
        a.record.assert_cleaned_once();
        late.record.assert_cleaned_once();
        assert_eq!(sessions.state(&b.id), Some(State::Streaming));
        assert!(store.list().unwrap() == handles[1..]);
        drop((a, b, late, pairing, store, sessions));

        let store = open();
        let pairing = receiver(store.clone());
        let mut sessions = Sessions::new(2, TIMEOUT);
        let mut a = admit(&mut sessions, &pairing, 1);
        let mut b = admit(&mut sessions, &pairing, 2);
        assert!(verify(&mut a.requests, &first, START).1.channel.is_none());
        assert!(verify(&mut b.requests, &second, START).1.channel.is_some());
        sessions.advance_to(START).unwrap();
        trust_cli::run(&store, "--forget-all-pairings", None, &mut display).unwrap();
        sessions.advance_to(TICK).unwrap();
        b.record.assert_cleaned_once();
        assert!(open().list().unwrap().is_empty());
    }
}
