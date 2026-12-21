use openplayd::playback::{
    Command, Completion, Error, FetchError, MAX_SEGMENT_BYTES, Output, OutputError,
    PlaybackController, PlaylistStore, Rate, RequestId, SegmentSource,
};
use std::{
    cell::{Cell, RefCell},
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    rc::Rc,
    time::Duration,
};

const EN: &str = include_str!("fixtures/hls/t6/en.m3u8");
const FR: &str = include_str!("fixtures/hls/t6/fr.m3u8");
const REPLACED: &str = include_str!("fixtures/hls/t6/fr-replaced.m3u8");
const TIMEOUT: Duration = Duration::from_secs(3);

// Both ends run on the test thread. Holding the accepted socket delays a reply
// until the next scripted step, without relying on scheduling or sleeps.
#[derive(Clone)]
struct Local {
    address: SocketAddr,
    pending: Rc<RefCell<Option<(RequestId, TcpStream)>>>,
    requests: Rc<Cell<usize>>,
}

fn get(address: SocketAddr, uri: &str) -> TcpStream {
    let mut client = TcpStream::connect_timeout(&address, TIMEOUT).unwrap();
    client.set_read_timeout(Some(TIMEOUT)).unwrap();
    client.set_write_timeout(Some(TIMEOUT)).unwrap();
    write!(client, "GET /{uri} HTTP/1.0\r\n\r\n").unwrap();
    client
}

impl SegmentSource for Local {
    fn start(&mut self, id: RequestId, uri: &str) {
        let client = get(self.address, uri);
        assert!(self.pending.replace(Some((id, client))).is_none());
        self.requests.set(self.requests.get() + 1);
    }

    fn cancel(&mut self, id: &RequestId) {
        let (active, client) = self.pending.take().unwrap();
        assert_eq!(&active, id);
        drop(client);
    }
}

type SeekLog = Vec<(Duration, Vec<u8>)>;

#[derive(Clone, Default)]
struct Sink {
    reject: Rc<Cell<bool>>,
    seeks: Rc<RefCell<SeekLog>>,
    stops: Rc<Cell<usize>>,
    stop_attempts: Rc<Cell<usize>>,
    rate: Rc<Cell<Option<Rate>>>,
}

impl Output for Sink {
    fn apply(&mut self, command: Command<'_>) -> Result<(), OutputError> {
        if matches!(command, Command::Stop) {
            self.stop_attempts.set(self.stop_attempts.get() + 1);
        }
        if self.reject.get() {
            return Err(OutputError);
        }
        match command {
            Command::Seek {
                offset, segment, ..
            } => {
                self.seeks.borrow_mut().push((offset, segment.to_vec()));
            }
            Command::Rate(rate) => self.rate.set(Some(rate)),
            Command::Stop => self.stops.set(self.stops.get() + 1),
        }
        Ok(())
    }
}

struct Server {
    listener: TcpListener,
    local: Local,
    sink: Sink,
}

type Player = PlaybackController<Local, Sink>;

fn fixture() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let local = Local {
        address: listener.local_addr().unwrap(),
        pending: Rc::default(),
        requests: Rc::default(),
    };
    Server {
        listener,
        local,
        sink: Sink::default(),
    }
}

fn setup() -> (Server, Player) {
    let server = fixture();
    let player = server.player();
    (server, player)
}

impl Server {
    fn player(&self) -> Player {
        let en = self.playlist("en.m3u8");
        let fr = self.playlist("fr.m3u8");
        let tracks = PlaylistStore::parse([("en", en.as_str()), ("fr", fr.as_str())]).unwrap();
        Player::new(tracks, self.local.clone(), self.sink.clone())
    }

    fn receive(&self, expected: &str) -> TcpStream {
        let socket = self.listener.accept().unwrap().0;
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        socket.set_write_timeout(Some(TIMEOUT)).unwrap();
        let mut input = BufReader::new(socket);
        let mut header = String::new();
        input.read_line(&mut header).unwrap();
        input.read_line(&mut header).unwrap();
        assert_eq!(header, format!("GET /{expected} HTTP/1.0\r\n\r\n"));
        input.into_inner()
    }

    fn accept(&self, expected: &str) -> (RequestId, TcpStream) {
        let id = self.local.pending.borrow().as_ref().unwrap().0.clone();
        (id, self.receive(expected))
    }

    fn exchange(&self, path: &str, client: TcpStream) -> Result<String, FetchError> {
        let mut socket = self.receive(path);
        let body = match path {
            "en.m3u8" => EN,
            "fr.m3u8" => FR,
            "fr-replaced.m3u8" => REPLACED,
            "en-0.ts" | "en-1.ts" | "fr-0.ts" | "fr-1.ts" | "new.ts" => &format!("clear:{path}"),
            "missing.ts" => "",
            _ => panic!("unknown fixture"),
        };
        if body.is_empty() {
            write!(socket, "HTTP/1.0 404 Not Found\r\n\r\n").unwrap();
        } else {
            write!(socket, "HTTP/1.0 200 OK\r\n\r\n{body}").unwrap();
        }
        drop(socket);
        let mut input = BufReader::new(client);
        let mut status = String::new();
        input.read_line(&mut status).unwrap();
        input.read_line(&mut status).unwrap();
        if status == "HTTP/1.0 404 Not Found\r\n\r\n" {
            return Err(FetchError::Missing);
        }
        assert_eq!(status, "HTTP/1.0 200 OK\r\n\r\n");
        let mut data = String::new();
        input
            .take(MAX_SEGMENT_BYTES as u64 + 1)
            .read_to_string(&mut data)
            .unwrap();
        if data.len() > MAX_SEGMENT_BYTES {
            return Err(FetchError::TooLarge);
        }
        Ok(data)
    }

    fn playlist(&self, path: &str) -> String {
        self.exchange(path, get(self.local.address, path)).unwrap()
    }

    fn reply(&self, player: &mut Player, path: &str) -> Result<Completion, Error> {
        let (id, client) = self.local.pending.take().unwrap();
        match self.exchange(path, client) {
            Ok(data) => player.complete(&id, Ok(data.as_bytes())),
            Err(error) => player.complete(&id, Err(error)),
        }
    }

    // Retire the read before injecting an adapter result without a wire reply.
    fn retire(&self, path: &str) -> RequestId {
        let (id, _client) = self.local.pending.take().unwrap();
        drop(self.receive(path));
        id
    }
}

#[test]
fn latest_seek_wins_and_replacement_preserves_language() {
    let (server, mut player) = setup();
    player.select_language("fr").unwrap();
    player.seek(Duration::ZERO).unwrap();
    let (old, mut delayed) = server.accept("fr-0.ts");
    let target = Duration::from_millis(1750);
    player.seek(target).unwrap();
    assert_eq!(delayed.read(&mut [0]).unwrap(), 0);
    assert_eq!(player.snapshot().position, None);
    assert_eq!(
        server.reply(&mut player, "fr-1.ts"),
        Ok(Completion::Applied)
    );
    assert_eq!(player.complete(&old, Ok(b"late")), Ok(Completion::Stale));
    assert_eq!(player.snapshot().position, Some(target));
    assert_eq!(
        &*server.sink.seeks.borrow(),
        &[(Duration::from_millis(250), b"clear:fr-1.ts".to_vec())]
    );

    player.seek(Duration::ZERO).unwrap();
    let (obsolete, mut delayed) = server.accept("fr-0.ts");
    player
        .replace(
            PlaylistStore::parse([
                ("en", EN),
                ("fr", server.playlist("fr-replaced.m3u8").as_str()),
            ])
            .unwrap(),
        )
        .unwrap();
    assert_eq!(delayed.read(&mut [0]).unwrap(), 0);
    assert_eq!(player.language(), "fr");
    player.seek(Duration::ZERO).unwrap();
    assert_eq!(
        player.complete(&obsolete, Err(FetchError::Missing)),
        Ok(Completion::Stale)
    );
    assert_eq!(server.reply(&mut player, "new.ts"), Ok(Completion::Applied));
    assert_eq!(server.local.requests.get(), 4);
}

#[test]
fn missing_segment_exhausts_exactly_three_attempts_then_stop_cancels_a_retry() {
    let (server, mut player) = setup();
    player.select_language("fr").unwrap();
    player
        .replace(
            PlaylistStore::parse([("fr", server.playlist("fr-replaced.m3u8").as_str())]).unwrap(),
        )
        .unwrap();
    let target = Duration::from_secs(2);
    player.seek(target).unwrap();
    for _ in 0..2 {
        assert_eq!(
            server.reply(&mut player, "missing.ts"),
            Ok(Completion::Retrying)
        );
    }
    assert_eq!(
        server.reply(&mut player, "missing.ts"),
        Err(Error::Exhausted(FetchError::Missing))
    );
    assert_eq!(player.snapshot().position, None);
    assert_eq!(server.local.requests.get(), 3);
    player.seek(target).unwrap();
    assert_eq!(
        server.reply(&mut player, "missing.ts"),
        Ok(Completion::Retrying)
    );
    let (retry, mut delayed) = server.accept("missing.ts");
    player.stop().unwrap();
    player.stop().unwrap();
    assert_eq!(delayed.read(&mut [0]).unwrap(), 0);
    assert_eq!(
        player.complete(&retry, Err(FetchError::Missing)),
        Ok(Completion::Stale)
    );
    assert_eq!(player.seek(target), Err(Error::Stopped));
    assert_eq!(server.local.requests.get(), 5);
    assert_eq!(server.sink.stops.get(), 1);
    assert!(player.snapshot().stopped);
}

#[test]
fn failed_output_never_acknowledges_intent_or_reopens_after_stop() {
    let (server, mut player) = setup();
    player.set_rate(Rate::Normal).unwrap();
    player.seek(Duration::ZERO).unwrap();
    assert_eq!(
        server.reply(&mut player, "en-0.ts"),
        Ok(Completion::Applied)
    );
    let acknowledged = player.snapshot();
    assert_eq!(server.sink.rate.get(), Some(Rate::Normal));
    assert_eq!(acknowledged.rate, Rate::Normal);
    assert_eq!(acknowledged.position, Some(Duration::ZERO));
    server.sink.reject.set(true);
    assert_eq!(player.set_rate(Rate::Paused), Err(Error::Output));
    player.seek(Duration::from_secs(2)).unwrap();
    assert_eq!(server.reply(&mut player, "en-1.ts"), Err(Error::Output));
    player.seek(Duration::ZERO).unwrap();
    let (late, mut socket) = server.accept("en-0.ts");
    assert_eq!(player.stop(), Err(Error::Output));
    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    assert_eq!(player.complete(&late, Ok(b"stale")), Ok(Completion::Stale));
    assert_eq!(player.snapshot(), acknowledged);
    assert_eq!(player.seek(Duration::ZERO), Err(Error::Stopped));
    assert_eq!(player.set_rate(Rate::Normal), Err(Error::Stopped));
    server.sink.reject.set(false);
    player.stop().unwrap();
    assert!(player.snapshot().stopped);
    assert_eq!(player.snapshot().rate, Rate::Paused);
}

#[test]
fn sessions_and_invalid_edits_cannot_displace_an_active_request() {
    let (a, mut first) = setup();
    let (b, mut second) = setup();
    first.select_language("FR").unwrap();
    first.seek(Duration::ZERO).unwrap();
    second.seek(Duration::ZERO).unwrap();
    let (foreign, mut socket) = a.accept("fr-0.ts");
    assert_eq!(
        second.complete(&foreign, Ok(b"wrong")),
        Ok(Completion::Stale)
    );
    assert_eq!(second.select_language("de"), Err(Error::UnknownLanguage));
    assert_eq!(
        second.replace(PlaylistStore::parse([("fr", FR)]).unwrap()),
        Err(Error::UnknownLanguage)
    );
    assert_eq!(second.seek(Duration::from_secs(4)), Err(Error::OutOfRange));
    assert_eq!(second.language(), "en");
    drop(first);
    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    assert_eq!(a.sink.stops.get(), 1);
    assert_eq!(b.reply(&mut second, "en-0.ts"), Ok(Completion::Applied));
    assert_eq!(b.local.requests.get(), 1);
}

#[test]
fn language_change_and_explicit_cancel_invalidate_late_retries() {
    let (server, mut player) = setup();
    player.seek(Duration::ZERO).unwrap();
    let (old, mut socket) = server.accept("en-0.ts");
    player.select_language("fr").unwrap();
    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    player.seek(Duration::ZERO).unwrap();
    let timed_out = server.retire("fr-0.ts");
    assert_eq!(
        player.complete(&timed_out, Err(FetchError::Timeout)),
        Ok(Completion::Retrying)
    );
    let (retry, mut socket) = server.accept("fr-0.ts");
    assert_ne!(timed_out, retry);
    assert_eq!(
        player.complete(&timed_out, Ok(b"late")),
        Ok(Completion::Stale)
    );
    player.cancel();
    player.cancel();
    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    for id in [old, retry] {
        assert_eq!(
            player.complete(&id, Err(FetchError::Timeout)),
            Ok(Completion::Stale)
        );
    }
    assert_eq!(server.local.requests.get(), 3);
    assert_eq!(player.snapshot().position, None);
    assert!(server.sink.seeks.borrow().is_empty());
}

#[test]
fn invalid_segment_sizes_are_terminal_and_never_reach_output() {
    let (server, mut player) = setup();
    let data = vec![0; MAX_SEGMENT_BYTES + 1];
    for response in [Ok(&data[..0]), Ok(&data[..]), Err(FetchError::TooLarge)] {
        player.seek(Duration::ZERO).unwrap();
        let id = server.retire("en-0.ts");
        assert_eq!(player.complete(&id, response), Err(Error::InvalidSegment));
        assert_eq!(
            player.complete(&id, Ok(b"duplicate")),
            Ok(Completion::Stale)
        );
    }
    assert_eq!(server.local.requests.get(), 3);
    assert!(server.sink.seeks.borrow().is_empty());
    player.seek(Duration::ZERO).unwrap();
    let id = server.retire("en-0.ts");
    assert_eq!(
        player.complete(&id, Ok(&data[..MAX_SEGMENT_BYTES])),
        Ok(Completion::Applied)
    );
}

mod registry {
    use super::*;
    use openplayd::{
        auth::{Decision, Provider},
        playback::{PlaybackSession, PlaybackSessions},
        session::{ConnectionId, State},
    };
    use std::task::Poll;

    struct Policy(Decision);
    impl Provider for Policy {
        fn poll(&mut self, _: Duration) -> Poll<Decision> {
            Poll::Ready(self.0)
        }
    }
    type Sessions = PlaybackSessions<Policy, Local, Sink>;
    const SECOND: Duration = Duration::from_secs(1);

    fn admit(sessions: &mut Sessions, key: u64, expiry: Duration) -> PlaybackSession<Local, Sink> {
        sessions
            .connect(
                ConnectionId(key),
                Policy(Decision::Granted { expires_at: expiry }),
            )
            .unwrap()
    }

    #[test]
    fn expiry_cancels_only_its_reader_and_reconnect_rejects_old_results() {
        let mut sessions = Sessions::new(2, SECOND);
        let (a, b) = (fixture(), fixture());
        let first = admit(&mut sessions, 1, SECOND);
        let second = admit(&mut sessions, 2, 4 * SECOND);
        assert!(sessions.start(&first, || panic!("not authorized")).is_err());
        sessions.advance_to(Duration::ZERO).unwrap();
        sessions.start(&first, || a.player()).unwrap();
        sessions.start(&second, || b.player()).unwrap();
        sessions.select_language(&first, "fr").unwrap();
        let expired = sessions.seek(&first, Duration::ZERO).unwrap();
        let (old, mut socket) = a.accept("fr-0.ts");
        let live = sessions.seek(&second, SECOND).unwrap();
        sessions.advance_to(SECOND).unwrap();
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        assert_eq!(sessions.state(&first), None);
        assert_eq!(a.sink.stops.get(), 1);
        assert_eq!(b.sink.stops.get(), 0);
        let replacement = admit(&mut sessions, 1, 5 * SECOND);
        sessions.advance_to(SECOND).unwrap();
        sessions.start(&replacement, || a.player()).unwrap();
        assert_eq!(
            sessions
                .complete(&replacement, &expired, &old, Err(FetchError::Missing))
                .unwrap(),
            Completion::Stale
        );
        assert_eq!(a.local.requests.get(), 1);
        sessions.stop(&first).unwrap();
        assert_eq!(sessions.state(&replacement), Some(State::Streaming));
        let (id, client) = b.local.pending.take().unwrap();
        let body = b.exchange("en-0.ts", client).unwrap();
        assert_eq!(
            sessions
                .complete(&second, &live, &id, Ok(body.as_bytes()))
                .unwrap(),
            Completion::Applied
        );
        assert_eq!(sessions.snapshot(&second).unwrap().position, Some(SECOND));
        sessions.shutdown().unwrap();
        assert_eq!((a.sink.stops.get(), b.sink.stops.get()), (2, 1));
    }

    #[test]
    fn seek_rotates_generation_and_stop_cancels_retry() {
        let server = fixture();
        let mut sessions = Sessions::new(1, SECOND);
        let owner = admit(&mut sessions, 1, 10 * SECOND);
        sessions.advance_to(Duration::ZERO).unwrap();
        sessions.start(&owner, || server.player()).unwrap();
        sessions.select_language(&owner, "fr").unwrap();
        let old = sessions.seek(&owner, Duration::ZERO).unwrap();
        let (obsolete, mut delayed) = server.accept("fr-0.ts");
        assert!(sessions.seek(&owner, Duration::MAX).is_err());
        let current = sessions.seek(&owner, 2 * SECOND).unwrap();
        assert_ne!(old, current);
        assert_eq!(delayed.read(&mut [0]).unwrap(), 0);
        let (id, client) = server.local.pending.take().unwrap();
        let data = server.exchange("fr-1.ts", client).unwrap();
        for (ticket, request) in [(&old, &id), (&current, &obsolete)] {
            assert_eq!(
                sessions
                    .complete(&owner, ticket, request, Ok(b"late"))
                    .unwrap(),
                Completion::Stale
            );
        }
        assert_eq!(
            sessions
                .complete(&owner, &current, &id, Ok(data.as_bytes()))
                .unwrap(),
            Completion::Applied
        );
        assert_eq!(
            &*server.sink.seeks.borrow(),
            &[(Duration::from_millis(500), b"clear:fr-1.ts".to_vec())]
        );
        sessions.set_rate(&owner, Rate::Paused).unwrap();
        assert_eq!(sessions.state(&owner), Some(State::Paused));
        sessions.set_rate(&owner, Rate::Normal).unwrap();
        let text = server.playlist("fr-replaced.m3u8");
        sessions
            .replace(
                &owner,
                PlaylistStore::parse([("fr", text.as_str())]).unwrap(),
            )
            .unwrap();
        let ticket = sessions.seek(&owner, 2 * SECOND).unwrap();
        let (id, client) = server.local.pending.take().unwrap();
        let failure = server.exchange("missing.ts", client).unwrap_err();
        assert_eq!(
            sessions
                .complete(&owner, &ticket, &id, Err(failure))
                .unwrap(),
            Completion::Retrying
        );
        let (retry, mut socket) = server.accept("missing.ts");
        sessions.stop(&owner).unwrap();
        sessions.stop(&owner).unwrap();
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        assert_eq!(
            sessions
                .complete(&owner, &ticket, &retry, Err(FetchError::Timeout))
                .unwrap(),
            Completion::Stale
        );
        assert_eq!(server.local.requests.get(), 4);
        assert_eq!(server.sink.stops.get(), 1);
    }

    #[test]
    fn shutdown_reports_refusal_once_and_still_releases_both_readers() {
        let mut sessions = Sessions::new(2, SECOND);
        let (a, b) = (fixture(), fixture());
        let first = admit(&mut sessions, 1, SECOND);
        let second = admit(&mut sessions, 2, SECOND);
        sessions.advance_to(Duration::ZERO).unwrap();
        sessions.start(&first, || a.player()).unwrap();
        sessions.start(&second, || b.player()).unwrap();
        sessions.seek(&first, Duration::ZERO).unwrap();
        sessions.seek(&second, Duration::ZERO).unwrap();
        let (_, mut left) = a.accept("en-0.ts");
        let (_, mut right) = b.accept("en-0.ts");
        a.sink.reject.set(true);
        assert!(matches!(
            sessions.shutdown(),
            Err(openplayd::session::Error::Shutdown(_))
        ));
        sessions.shutdown().unwrap();
        assert_eq!(left.read(&mut [0]).unwrap(), 0);
        assert_eq!(right.read(&mut [0]).unwrap(), 0);
        assert_eq!(sessions.state(&first), None);
        assert_eq!(sessions.state(&second), None);
        assert_eq!(a.sink.stop_attempts.get(), 1);
        assert_eq!(b.sink.stops.get(), 1);
    }

    #[test]
    fn denial_never_builds_output_and_paused_expiry_releases_slot() {
        let mut sessions = Sessions::new(1, SECOND);
        let denied = sessions
            .connect(ConnectionId(1), Policy(Decision::Denied))
            .unwrap();
        sessions.advance_to(Duration::ZERO).unwrap();
        assert!(sessions.start(&denied, || panic!("denied")).is_err());
        let server = fixture();
        let owner = admit(&mut sessions, 1, SECOND);
        sessions.advance_to(Duration::ZERO).unwrap();
        sessions.start(&owner, || server.player()).unwrap();
        server.sink.reject.set(true);
        assert!(sessions.set_rate(&owner, Rate::Paused).is_err());
        assert_eq!(sessions.state(&owner), Some(State::Streaming));
        server.sink.reject.set(false);
        sessions.set_rate(&owner, Rate::Paused).unwrap();
        sessions.advance_to(SECOND).unwrap();
        assert_eq!(server.sink.stops.get(), 1);
        assert!(sessions.seek(&owner, Duration::ZERO).is_err());
        assert_eq!(server.local.requests.get(), 0);
    }
}
