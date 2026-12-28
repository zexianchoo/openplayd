use super::*;
use crate::{
    auth::{Decision, Provider},
    session::{Command, ConnectionId, Phase, Registry, Shutdown},
};
use std::{
    sync::mpsc::{self, Sender},
    task::Poll,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(5);
const DMAP: &str = "application/x-dmap-tagged";
const FIRST: Option<&str> = Some("seq=44;rtptime=4294967295");
const SECOND: Option<&str> = Some("rtptime=1");

struct Allow;
impl Provider for Allow {
    fn poll(&mut self, _: Duration) -> Poll<Decision> {
        Poll::Ready(Decision::Granted {
            expires_at: Duration::from_secs(60),
        })
    }
}
impl Shutdown for Allow {
    fn run(&mut self, _: Phase) -> io::Result<()> {
        Ok(())
    }
}
fn session() -> (Registry<Allow, Allow>, SessionId) {
    let mut sessions = Registry::new(1, TIMEOUT);
    let id = sessions.connect(ConnectionId(1), Allow, Allow).unwrap();
    sessions.step(&id, Command::Authorize).unwrap();
    sessions.advance_to(Duration::ZERO).unwrap();
    (sessions, id)
}

type Event = Option<(String, Option<u32>)>;
struct Memory(Sender<Event>);
impl Sink for Memory {
    fn present(&mut self, metadata: &Metadata, cover: Option<&Cover>) {
        self.0
            .send(Some((
                metadata.title.clone().unwrap(),
                cover.map(|c| c.width),
            )))
            .unwrap();
    }
    fn clear(&mut self) {
        self.0.send(None).unwrap();
    }
}
fn title(text: &str) -> Vec<u8> {
    tests::track(text.as_bytes())
}
fn picture(width: u32) -> Vec<u8> {
    tests::png_image(width, 1)
}
fn event(text: &str, width: Option<u32>) -> Event {
    Some((text.into(), width))
}

#[test]
fn authoritative_owner_order_and_matching_rtp_only() {
    let (_sessions, owner) = session();
    let (_other, other) = session(); // same numeric connection key, new allocation
    let (tx, rx) = mpsc::channel();
    let mut output = NowPlaying::new(&owner, Instant::now() + TIMEOUT, Memory(tx)).unwrap();
    assert!(!output.parameter(&other, DMAP, FIRST, 1, &title("wrong")));
    assert!(!output.parameter(&owner, "image/png", FIRST, 1, &picture(2)));
    assert!(output.parameter(&owner, DMAP, FIRST, 1, &title("one")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("one", None));
    for info in [
        None,
        SECOND,
        Some("rtptime=4294967296"),
        Some("rtptime=1;rtptime=4294967295"),
        Some("seq=65536;rtptime=4294967295"),
    ] {
        assert!(!output.parameter(&owner, "image/png", info, 2, &picture(3)));
    }
    assert!(!output.parameter(&owner, "image/png", FIRST, 2, b"https://example.invalid"));
    assert!(!output.parameter(&other, "image/png", FIRST, 2, &picture(5)));
    assert!(!output.parameter(&owner, DMAP, SECOND, 1, &title("late")));
    assert!(output.parameter(&owner, "image/png", FIRST, 2, &picture(4)));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("one", Some(4)));
    assert!(!output.parameter(&owner, DMAP, SECOND, 3, &[0; 4]));
    assert!(!output.parameter(&owner, "image/none", FIRST, 2, &[]));
    assert!(rx.try_recv().is_err());
    assert!(output.parameter(&owner, "image/none", FIRST, 3, &[]));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("one", None));
    assert!(output.parameter(&owner, DMAP, SECOND, 4, &title("two")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("two", None));
    assert!(!output.parameter(&owner, DMAP, FIRST, 5, &title("late")));
    assert!(!output.parameter(&owner, "image/jpeg", FIRST, 5, &tests::jpeg_image(None)));
    output.reset();
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    assert!(!output.parameter(&owner, DMAP, FIRST, 3, &title("replay")));
    assert!(output.parameter(&owner, DMAP, None, 6, &title("text only")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("text only", None));
    assert!(!output.parameter(&owner, "image/png", None, 7, &picture(5)));
    drop(output);
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    assert!(rx.try_recv().is_err());
}

#[test]
fn one_decoder_and_only_latest_pending_can_publish() {
    let (_sessions, owner) = session();
    let (tx, rx) = mpsc::channel();
    let (entered, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let mut output = NowPlaying::with_decoder(
        &owner,
        Instant::now() + TIMEOUT,
        Memory(tx),
        move |mime, bytes| {
            let result = Cover::decode(mime, bytes);
            entered.send(result.as_ref().map(|c| c.width)).unwrap();
            gate.recv_timeout(TIMEOUT).unwrap();
            result
        },
    )
    .unwrap();
    assert!(output.parameter(&owner, DMAP, FIRST, 1, &title("one")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("one", None));
    assert!(output.parameter(&owner, "image/png", FIRST, 2, &picture(1)));
    assert_eq!(started.recv_timeout(TIMEOUT).unwrap(), Some(1));
    assert!(output.parameter(&owner, "image/png", FIRST, 3, &picture(2)));
    assert!(output.parameter(&owner, DMAP, SECOND, 4, &title("two")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("two", None));
    for order in 5..=7 {
        assert!(output.parameter(&owner, "image/png", SECOND, order, &picture(order as u32)));
    }
    assert!(started.try_recv().is_err());
    release.send(()).unwrap();
    assert_eq!(started.recv_timeout(TIMEOUT).unwrap(), Some(7));
    assert!(output.parameter(&owner, "image/png", SECOND, 8, &picture(8)));
    release.send(()).unwrap();
    assert_eq!(started.recv_timeout(TIMEOUT).unwrap(), Some(8));
    release.send(()).unwrap();
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("two", Some(8)));
    assert!(output.parameter(&owner, "image/png", SECOND, 9, &picture(9)));
    assert_eq!(started.recv_timeout(TIMEOUT).unwrap(), Some(9));
    assert!(output.parameter(&owner, "image/png", SECOND, 10, &picture(10)));
    output.reset();
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    release.send(()).unwrap();
    drop(output);
    assert!(started.try_recv().is_err());
    assert!(rx.try_recv().is_err());
}

#[test]
fn grant_loss_during_decode_cannot_publish_or_restart() {
    let (_sessions, owner) = session();
    let (tx, rx) = mpsc::channel();
    assert!(NowPlaying::new(&owner, Instant::now(), Memory(tx.clone())).is_err());
    assert!(rx.try_recv().is_err());
    let (entered, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let mut output = NowPlaying::with_decoder(
        &owner,
        Instant::now() + TIMEOUT,
        Memory(tx),
        move |mime, bytes| {
            let result = Cover::decode(mime, bytes);
            entered.send(()).unwrap();
            gate.recv_timeout(TIMEOUT).unwrap();
            result
        },
    )
    .unwrap();
    assert!(output.parameter(&owner, DMAP, SECOND, 1, &title("last")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("last", None));
    assert!(output.parameter(&owner, "image/jpeg", SECOND, 2, &tests::jpeg_image(None)));
    started.recv_timeout(TIMEOUT).unwrap();
    assert!(output.parameter(&owner, "image/png", SECOND, 3, &picture(3)));
    // Move the exclusive deadline while the codec is held, without sleeping.
    output.shared.lock().expires = Instant::now();
    release.send(()).unwrap();
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    assert!(!output.parameter(&owner, DMAP, SECOND, 4, &title("expired")));
    drop(output);
    assert!(rx.try_recv().is_err());
    assert!(started.try_recv().is_err());
}

#[test]
fn disconnect_clears_before_joining_a_delayed_decode() {
    let (_sessions, owner) = session();
    let (tx, rx) = mpsc::channel();
    let (entered, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let mut output = NowPlaying::with_decoder(
        &owner,
        Instant::now() + TIMEOUT,
        Memory(tx),
        move |mime, bytes| {
            entered.send(()).unwrap();
            gate.recv_timeout(TIMEOUT).unwrap();
            Cover::decode(mime, bytes)
        },
    )
    .unwrap();
    assert!(output.parameter(&owner, DMAP, SECOND, 1, &title("last")));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), event("last", None));
    assert!(output.parameter(&owner, "image/png", SECOND, 2, &picture(3)));
    started.recv_timeout(TIMEOUT).unwrap();
    let disconnect = thread::spawn(move || drop(output));
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), None);
    release.send(()).unwrap();
    disconnect.join().unwrap();
    assert!(rx.try_recv().is_err());
}
