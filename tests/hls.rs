use openplayd::playback::{
    Command, Completion, Error, FetchError, Output, OutputError, PlaybackController, PlaylistStore,
    Rate, RequestId, SegmentSource,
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

impl SegmentSource for Local {
    fn start(&mut self, id: RequestId, uri: &str) {
        let mut client = TcpStream::connect_timeout(&self.address, TIMEOUT).unwrap();
        client.set_read_timeout(Some(TIMEOUT)).unwrap();
        client.set_write_timeout(Some(TIMEOUT)).unwrap();
        write!(client, "GET /{uri} HTTP/1.0\r\n\r\n").unwrap();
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
}

impl Output for Sink {
    fn apply(&mut self, command: Command<'_>) -> Result<(), OutputError> {
        if self.reject.get() {
            return Err(OutputError);
        }
        match command {
            Command::Seek {
                offset, segment, ..
            } => {
                self.seeks.borrow_mut().push((offset, segment.to_vec()));
            }
            Command::Rate(_) => (),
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

fn setup() -> (Server, Player) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let local = Local {
        address: listener.local_addr().unwrap(),
        pending: Rc::default(),
        requests: Rc::default(),
    };
    let sink = Sink::default();
    let tracks = PlaylistStore::parse([("en", EN), ("fr", FR)]).unwrap();
    let player = Player::new(tracks, local.clone(), sink.clone());
    (
        Server {
            listener,
            local,
            sink,
        },
        player,
    )
}

impl Server {
    fn accept(&self, expected: &str) -> (RequestId, TcpStream) {
        let id = self.local.pending.borrow().as_ref().unwrap().0.clone();
        let socket = self.listener.accept().unwrap().0;
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        socket.set_write_timeout(Some(TIMEOUT)).unwrap();
        let mut input = BufReader::new(socket);
        let mut header = String::new();
        input.read_line(&mut header).unwrap();
        input.read_line(&mut header).unwrap();
        assert_eq!(header, format!("GET /{expected} HTTP/1.0\r\n\r\n"));
        (id, input.into_inner())
    }

    fn reply(&self, player: &mut Player, path: &str) -> Result<Completion, Error> {
        let (id, mut socket) = self.accept(path);
        let (_, mut client) = self.local.pending.take().unwrap();
        if path == "missing.ts" {
            write!(socket, "HTTP/1.0 404 Not Found\r\n\r\n").unwrap();
        } else {
            write!(socket, "HTTP/1.0 200 OK\r\n\r\nclear:{path}").unwrap();
        }
        drop(socket);
        let mut data = String::new();
        client.read_to_string(&mut data).unwrap();
        let response = data
            .strip_prefix("HTTP/1.0 200 OK\r\n\r\n")
            .map(str::as_bytes)
            .ok_or(FetchError::Missing);
        player.complete(&id, response)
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
        .replace(PlaylistStore::parse([("en", EN), ("fr", REPLACED)]).unwrap())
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
        .replace(PlaylistStore::parse([("fr", REPLACED)]).unwrap())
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
