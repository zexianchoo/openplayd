//! Serves one video to the local decoder over loopback.
//!
//! The decoder never sees a sender's URL or contacts anything else. It is given
//! names that exist only here, behind an unguessable path, and every byte comes
//! through a [`Fetcher`]. Each decoder start is a new generation with its own
//! fetcher. Requests of older ones are cut off on both sides, and can no longer
//! report a failure or hold a place in the cache.
use super::{
    Reason,
    fetch::{Failure, Fetcher, Retry},
    playlist::{Media, Resource},
    source::{Kind, Source},
};
use cidermill_airplay::{OsRng, session::uuid_v4};
use std::{
    collections::{HashMap, VecDeque},
    fmt::Write as _,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// About 60 s of 4 Mbit/s, or 10 s of 25 Mbit/s.
const MAX_SEGMENT: usize = 32 * 1024 * 1024;
/// Segments fetched before the decoder asks.
const AHEAD: usize = 3;
/// Nothing more is fetched ahead beyond this.
const AHEAD_BYTES: usize = 48 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;
/// Chunks of a file held for the decoder, 16 MiB.
const CHUNKS: usize = 256;
/// Connections of the current decoder.
const MAX_CLIENTS: usize = 16;
/// All connections. A replaced one can take seconds to end during a name lookup
/// or connection attempt, which cannot be interrupted.
const MAX_THREADS: usize = 64;

/// A segment or an initialization map of one playlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Segment(usize, usize),
    Map(usize, usize),
}

enum Entry {
    /// Being fetched for this generation.
    Loading(u64),
    Ready(Arc<Vec<u8>>),
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Part, Entry>,
    queue: VecDeque<Part>,
}

struct Shared {
    /// Shut down and replaced with each generation.
    fetcher: Mutex<Arc<Fetcher>>,
    source: Source,
    prefix: String,
    stop: AtomicBool,
    generation: AtomicU64,
    /// First segment of each playlist for the current generation.
    starts: Mutex<[usize; 2]>,
    cache: Mutex<Cache>,
    changed: Condvar,
    failure: Mutex<Option<Reason>>,
    clients: Mutex<Vec<(u64, u64, TcpStream)>>,
    active: AtomicUsize,
}

/// Where a decoder starts reading.
#[derive(Debug, PartialEq, Eq)]
pub struct Start {
    pub url: String,
    pub demuxer: &'static str,
    /// How far into the input the wanted position is.
    pub skip: Duration,
}

/// Dropping this cancels every fetch and closes every connection.
pub struct Relay {
    address: SocketAddr,
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Relay {
    pub fn new(fetcher: Arc<Fetcher>, source: Source) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            fetcher: Mutex::new(fetcher),
            source,
            prefix: format!("/{}/", uuid_v4(&mut OsRng)),
            stop: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            starts: Mutex::default(),
            cache: Mutex::default(),
            changed: Condvar::new(),
            failure: Mutex::default(),
            clients: Mutex::default(),
            active: AtomicUsize::new(0),
        });
        let mut relay = Self {
            address,
            shared: shared.clone(),
            workers: Vec::new(),
        };
        relay
            .workers
            .push(thread::Builder::new().spawn(move || accept(&listener, &shared))?);
        for _ in 0..2 {
            let shared = relay.shared.clone();
            relay
                .workers
                .push(thread::Builder::new().spawn(move || shared.prefetch())?);
        }
        Ok(relay)
    }

    pub fn duration(&self) -> Option<Duration> {
        self.shared.source.duration()
    }

    /// Cuts off the previous decoder and prepares a new one at `position`.
    pub fn begin(&self, position: Duration) -> Start {
        let shared = &self.shared;
        let generation = {
            // Under this lock, so a stale failure cannot land after the reset.
            let mut failure = lock(&shared.failure);
            *failure = None;
            let mut fetcher = lock(&shared.fetcher);
            let fresh = Arc::new(fetcher.renew());
            // Otherwise a slow source could hold on to a reader for minutes.
            std::mem::replace(&mut *fetcher, fresh).shutdown();
            shared.generation.fetch_add(1, Ordering::SeqCst) + 1
        };
        lock(&shared.clients).retain(|(_, of, socket)| {
            let current = *of == generation;
            if !current {
                let _ = socket.shutdown(Shutdown::Both);
            }
            current
        });
        {
            let mut cache = lock(&shared.cache);
            cache.queue.clear();
            // A seek is a new authorization boundary. Keep clear media warm,
            // but never reuse a decrypted segment without a fresh key request.
            cache.entries.retain(|part, entry| {
                matches!(entry, Entry::Ready(_))
                    && shared
                        .resource(*part)
                        .is_some_and(|r| r.encryption.is_none())
            });
        }
        shared.changed.notify_all();
        let (name, demuxer, skip) = match &shared.source {
            Source::File { kind, .. } => ("file", kind.demuxer(), position),
            Source::Playlists { video, sound } => {
                let first = video.at(position);
                let mut start = video.segments[first].start;
                let mut starts = [first, 0];
                if let Some(sound) = sound {
                    starts[1] = sound.at(position);
                    // The decoder counts from the earlier of the two.
                    start = start.min(sound.segments[starts[1]].start);
                }
                *lock(&shared.starts) = starts;
                let name = if sound.is_some() {
                    "all.m3u8"
                } else {
                    "0.m3u8"
                };
                (name, "hls", position - start)
            }
        };
        Start {
            url: format!(
                "http://{}{}{generation}/{name}",
                self.address, shared.prefix
            ),
            demuxer,
            skip,
        }
    }

    /// Why the current decoder cannot be fed any more.
    pub fn failure(&self) -> Option<Reason> {
        *lock(&self.shared.failure)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        let shared = &self.shared;
        shared.stop.store(true, Ordering::SeqCst);
        lock(&shared.fetcher).shutdown();
        shared.changed.notify_all();
        for (_, _, socket) in lock(&shared.clients).drain(..) {
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Wakes the accept loop.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        // A name lookup or connection attempt cannot be interrupted. It ends by
        // itself within seconds, holding nothing that the next video needs.
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end
            && (shared.active.load(Ordering::SeqCst) > 0
                || self.workers.iter().any(|w| !w.is_finished()))
        {
            shared.changed.notify_all();
            thread::sleep(Duration::from_millis(2));
        }
        for worker in self.workers.drain(..).filter(JoinHandle::is_finished) {
            let _ = worker.join();
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    let mut serial = 0;
    for socket in listener.incoming() {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(socket) = socket else {
            // Out of descriptors, for example. Do not spin.
            thread::sleep(Duration::from_millis(10));
            continue;
        };
        if shared.active.fetch_add(1, Ordering::SeqCst) >= MAX_THREADS {
            shared.active.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        serial += 1;
        let worker = shared.clone();
        let spawned = thread::Builder::new().spawn(move || {
            let _ = worker.serve(socket, serial);
            lock(&worker.clients).retain(|(of, _, _)| *of != serial);
            worker.active.fetch_sub(1, Ordering::SeqCst);
        });
        if spawned.is_err() {
            shared.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The first byte wanted, and the last if there is one.
type Span = (u64, Option<u64>);

/// The path, and the range if there was one.
fn request(socket: &TcpStream) -> io::Result<(String, Option<Span>)> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let mut lines = BufReader::new(socket.take(8192)).lines();
    let first = lines.next().ok_or_else(invalid)??;
    let mut words = first.split(' ');
    let (Some("GET"), Some(path)) = (words.next(), words.next()) else {
        return Err(invalid());
    };
    let mut range = None;
    loop {
        let line = lines.next().ok_or_else(invalid)??;
        if line.is_empty() {
            return Ok((path.to_owned(), range));
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            let (first, last) = value.split_once('-').ok_or_else(invalid)?;
            let last = match last {
                "" => None,
                last => Some(last.parse().map_err(|_| invalid())?),
            };
            range = Some((first.parse().map_err(|_| invalid())?, last));
        }
    }
}

fn reply(mut socket: &TcpStream, status: &str, body: &[u8]) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes())?;
    socket.write_all(body)
}

impl Shared {
    fn stale(&self, generation: u64) -> bool {
        self.stop.load(Ordering::SeqCst) || self.generation.load(Ordering::SeqCst) != generation
    }

    /// The fetcher of `generation`, or `None` once that is over.
    fn fetcher(&self, generation: u64) -> Option<Arc<Fetcher>> {
        let fetcher = lock(&self.fetcher);
        (!self.stale(generation)).then(|| fetcher.clone())
    }

    /// Waits, and returns false once `generation` is over.
    fn pause(&self, generation: u64, time: Duration) -> bool {
        let end = Instant::now() + time;
        let mut cache = lock(&self.cache);
        while !self.stale(generation) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            cache = self
                .changed
                .wait_timeout(cache, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        false
    }

    fn fail(&self, generation: u64, reason: Reason) {
        let mut failure = lock(&self.failure);
        if !self.stale(generation) {
            failure.get_or_insert(reason);
        }
    }

    fn serve(&self, socket: TcpStream, serial: u64) -> io::Result<()> {
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        let (path, range) = request(&socket)?;
        let found = path
            .strip_prefix(&self.prefix)
            .and_then(|rest| rest.split_once('/'))
            .and_then(|(of, name)| Some((of.parse::<u64>().ok()?, name)))
            .filter(|(of, _)| !self.stale(*of));
        let Some((generation, name)) = found else {
            return reply(&socket, "404 Not Found", b"");
        };
        {
            let mut clients = lock(&self.clients);
            let current = clients.iter().filter(|(_, of, _)| *of == generation);
            if current.count() >= MAX_CLIENTS {
                drop(clients);
                return reply(&socket, "503 Service Unavailable", b"");
            }
            clients.push((serial, generation, socket.try_clone()?));
        }
        // `begin` may have looked at the list just before that.
        if self.stale(generation) {
            return Ok(());
        }
        let lists = match &self.source {
            Source::File { target, size, kind } => {
                if name != "file" {
                    return reply(&socket, "404 Not Found", b"");
                }
                let resource = Resource {
                    target: target.clone(),
                    range: None,
                    encryption: None,
                };
                return self.file(&socket, generation, &resource, *size, *kind, range);
            }
            Source::Playlists { video, sound } => [Some(video), sound.as_ref()],
        };
        if name == "all.m3u8" {
            return reply(&socket, "200 OK", MASTER.as_bytes());
        }
        let Some((list, part)) = part(name) else {
            return reply(&socket, "404 Not Found", b"");
        };
        let Some(media) = lists.get(list).copied().flatten() else {
            return reply(&socket, "404 Not Found", b"");
        };
        let Some(part) = part else {
            let first = lock(&self.starts)[list];
            return reply(&socket, "200 OK", listing(media, list, first).as_bytes());
        };
        match self.part(media, part, generation) {
            Ok(bytes) => {
                self.plan(media, part, generation);
                reply(&socket, "200 OK", &bytes)
            }
            Err(reason) => {
                self.fail(generation, reason);
                reply(&socket, "404 Not Found", b"")
            }
        }
    }

    /// Fetches a part for the decoder, trying again until the deadline.
    fn part(&self, media: &Media, part: Part, generation: u64) -> Result<Arc<Vec<u8>>, Reason> {
        let resource = resource(media, part).ok_or(Reason::Unsupported)?;
        let mut cache = lock(&self.cache);
        loop {
            // Checked under the lock, so an old one cannot claim a part anew.
            if self.stale(generation) {
                return Err(Reason::Unavailable);
            }
            match cache.entries.get(&part) {
                Some(Entry::Ready(bytes)) => return Ok(bytes.clone()),
                None => break,
                // A single attempt ahead of time. Take over if it fails.
                Some(Entry::Loading(_)) => {
                    cache = self
                        .changed
                        .wait_timeout(cache, Duration::from_millis(100))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
        }
        cache.entries.insert(part, Entry::Loading(generation));
        drop(cache);
        let mut retry = Retry::default();
        let result = loop {
            match self.fetch(resource, generation) {
                Ok(bytes) => break Ok(Arc::new(bytes)),
                Err(Failure::Final(reason)) => break Err(reason),
                Err(Failure::Temporary) => {
                    if !retry
                        .pause()
                        .is_some_and(|time| self.pause(generation, time))
                    {
                        break Err(Reason::Unavailable);
                    }
                }
            }
        };
        self.finish(part, generation, result.as_ref().ok().cloned());
        result
    }

    fn fetch(&self, resource: &Resource, generation: u64) -> Result<Vec<u8>, Failure> {
        let fetcher = self.fetcher(generation).ok_or(Failure::Temporary)?;
        if let Some(cipher) = &resource.encryption {
            // Fetch the ciphertext first so a slow body cannot hold a key.
            let bytes = fetcher.read_encrypted_segment(&resource.target, MAX_SEGMENT)?;
            if self.stale(generation) {
                return Err(Failure::Final(Reason::Unavailable));
            }
            let key = fetcher.read_key(&cipher.key)?;
            if self.stale(generation) {
                return Err(Failure::Final(Reason::Unavailable));
            }
            return super::encrypted::transport(bytes, &key, &cipher.iv);
        }
        let (_, bytes) = fetcher.read(&resource.target, resource.range, MAX_SEGMENT)?;
        // A playlist or a page here could make the decoder open something else.
        match is_segment(&bytes) {
            true => Ok(bytes),
            false => Err(Failure::Final(Reason::Unsupported)),
        }
    }

    fn finish(&self, part: Part, generation: u64, bytes: Option<Arc<Vec<u8>>>) {
        let mut cache = lock(&self.cache);
        // A newer generation may have started over with this part.
        if !matches!(cache.entries.get(&part), Some(Entry::Loading(of)) if *of == generation) {
            return;
        }
        match bytes {
            Some(bytes) => cache.entries.insert(part, Entry::Ready(bytes)),
            None => cache.entries.remove(&part),
        };
        drop(cache);
        self.changed.notify_all();
    }

    /// Forgets segments far from the one just served and queues the next ones.
    fn plan(&self, media: &Media, served: Part, generation: u64) {
        let Part::Segment(list, index) = served else {
            return;
        };
        let near = index.saturating_sub(1)..=index + AHEAD;
        let mut cache = lock(&self.cache);
        cache.entries.retain(|part, entry| match part {
            Part::Segment(of, at) => {
                *of != list || near.contains(at) || matches!(entry, Entry::Loading(_))
            }
            Part::Map(..) => true,
        });
        if self.stale(generation) {
            return;
        }
        for next in index + 1..=(index + AHEAD).min(media.segments.len() - 1) {
            let part = Part::Segment(list, next);
            if !cache.entries.contains_key(&part) && !cache.queue.contains(&part) {
                cache.queue.push_back(part);
            }
        }
        drop(cache);
        self.changed.notify_all();
    }

    fn resource(&self, part: Part) -> Option<&Resource> {
        let Source::Playlists { video, sound } = &self.source else {
            return None;
        };
        let media = match part {
            Part::Segment(1, _) | Part::Map(1, _) => sound.as_ref()?,
            _ => video,
        };
        resource(media, part)
    }

    fn prefetch(&self) {
        if !matches!(self.source, Source::Playlists { .. }) {
            return;
        }
        loop {
            let mut cache = lock(&self.cache);
            let part = loop {
                if self.stop.load(Ordering::SeqCst) {
                    return;
                }
                let held: usize = cache
                    .entries
                    .values()
                    .map(|entry| match entry {
                        Entry::Ready(bytes) => bytes.len(),
                        Entry::Loading(_) => 0,
                    })
                    .sum();
                if held < AHEAD_BYTES
                    && let Some(part) = cache.queue.pop_front()
                {
                    if cache.entries.contains_key(&part) {
                        continue;
                    }
                    break part;
                }
                cache = self
                    .changed
                    .wait_timeout(cache, Duration::from_millis(500))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            };
            // If this is already over, `begin` is about to remove the entry.
            let generation = self.generation.load(Ordering::SeqCst);
            cache.entries.insert(part, Entry::Loading(generation));
            drop(cache);
            let bytes = self
                .resource(part)
                .and_then(|resource| self.fetch(resource, generation).ok());
            self.finish(part, generation, bytes.map(Arc::new));
        }
    }

    /// Streams a file from any offset, resuming after network failures.
    fn file(
        &self,
        socket: &TcpStream,
        generation: u64,
        resource: &Resource,
        size: u64,
        kind: Kind,
        range: Option<(u64, Option<u64>)>,
    ) -> io::Result<()> {
        let (first, last) = range.unwrap_or((0, None));
        let end = last.map_or(size, |last| last.saturating_add(1).min(size));
        if first >= end {
            return reply(socket, "416 Range Not Satisfiable", b"");
        }
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nAccept-Ranges: bytes\r\n\
             Content-Range: bytes {first}-{}/{size}\r\nContent-Length: {}\r\n\r\n",
            end - 1,
            end - first
        );
        let mut client = socket;
        client.write_all(head.as_bytes())?;
        let (sender, chunks) = mpsc::sync_channel(CHUNKS);
        thread::scope(|scope| {
            thread::Builder::new().spawn_scoped(scope, || {
                let result = self.read_ahead(resource, first..end, size, kind, generation, &sender);
                if let Err(reason) = result {
                    self.fail(generation, reason);
                }
                drop(sender);
            })?;
            let result = chunks.iter().try_for_each(|chunk| client.write_all(&chunk));
            // Fails the next send, which ends the reader.
            drop(chunks);
            result
        })
    }

    fn read_ahead(
        &self,
        resource: &Resource,
        mut range: std::ops::Range<u64>,
        size: u64,
        kind: Kind,
        generation: u64,
        chunks: &mpsc::SyncSender<Vec<u8>>,
    ) -> Result<(), Reason> {
        let mut retry = Retry::default();
        while !range.is_empty() {
            let Some(fetcher) = self.fetcher(generation) else {
                return Ok(());
            };
            let result = fetcher.open(&resource.target, Some((range.start, None)));
            match result {
                Ok(mut opened) => {
                    // Another size means another file.
                    if opened.partial != Some((range.start, size)) {
                        return Err(Reason::Unsupported);
                    }
                    let whole = range.start == 0;
                    loop {
                        let want = (range.end - range.start).min(CHUNK as u64);
                        let mut chunk = Vec::with_capacity(want as usize);
                        let read = opened.body.by_ref().take(want).read_to_end(&mut chunk);
                        if whole && range.start == 0 && chunk.len() >= 12 {
                            let same = Kind::of(&chunk[..chunk.len().min(512)]) == Some(kind);
                            if !same {
                                return Err(Reason::Unsupported);
                            }
                        }
                        range.start += chunk.len() as u64;
                        let short = read.is_err() || (chunk.len() as u64) < want;
                        if !chunk.is_empty() {
                            retry = Retry::default();
                            if chunks.send(chunk).is_err() {
                                return Ok(());
                            }
                        }
                        if range.is_empty() || self.stale(generation) {
                            return Ok(());
                        }
                        if short {
                            break;
                        }
                    }
                }
                Err(Failure::Final(reason)) => return Err(reason),
                Err(Failure::Temporary) => {}
            }
            let pause = retry.pause().ok_or(Reason::Unavailable)?;
            if !self.pause(generation, pause) {
                return Ok(());
            }
        }
        Ok(())
    }
}

const MASTER: &str = "#EXTM3U\n#EXT-X-VERSION:7\n\
    #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"a\",DEFAULT=YES,AUTOSELECT=YES,URI=\"1.m3u8\"\n\
    #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\n0.m3u8\n";

/// `0.m3u8` is a list, `0/5.ts` a segment of it, and `0/m2.mp4` a map.
fn part(name: &str) -> Option<(usize, Option<Part>)> {
    if let Some(list) = name.strip_suffix(".m3u8") {
        return Some((list.parse().ok()?, None));
    }
    let (list, file) = name.split_once('/')?;
    let list = list.parse().ok()?;
    let (stem, _) = file.split_once('.')?;
    let part = match stem.strip_prefix('m') {
        Some(map) => Part::Map(list, map.parse().ok()?),
        None => Part::Segment(list, stem.parse().ok()?),
    };
    Some((list, Some(part)))
}

fn resource(media: &Media, part: Part) -> Option<&Resource> {
    match part {
        Part::Segment(_, index) => Some(&media.segments.get(index)?.resource),
        Part::Map(_, index) => media.maps.get(index),
    }
}

/// The playlist from segment `first` on, in names that only this relay knows.
fn listing(media: &Media, list: usize, first: usize) -> String {
    let rest = &media.segments[first.min(media.segments.len())..];
    let longest = rest.iter().map(|s| s.duration).max().unwrap_or_default();
    let mut out = format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:{first}\n\
         #EXT-X-PLAYLIST-TYPE:VOD\n",
        longest.as_secs() + 1
    );
    let mut map = None;
    for (index, segment) in rest.iter().enumerate() {
        if segment.discontinuity && index > 0 {
            out.push_str("#EXT-X-DISCONTINUITY\n");
        }
        if segment.map != map {
            map = segment.map;
            if let Some(map) = map {
                let _ = writeln!(out, "#EXT-X-MAP:URI=\"{list}/m{map}.mp4\"");
            }
        }
        // Newer decoders check that the name fits the content.
        let extension = match segment.resource.target.file().rsplit_once('.') {
            _ if segment.resource.encryption.is_some() => "ts",
            _ if segment.map.is_some() => "m4s",
            Some((_, name @ ("aac" | "ac3" | "ec3" | "mp3"))) => name,
            Some((_, "mp4" | "m4s" | "m4a" | "m4v" | "cmfv" | "cmfa")) => "m4s",
            _ => "ts",
        };
        let _ = writeln!(
            out,
            "#EXTINF:{:.6},\n{list}/{}.{extension}",
            segment.duration.as_secs_f64(),
            first + index
        );
    }
    out.push_str("#EXT-X-ENDLIST\n");
    out
}

/// Transport stream, MP4 boxes, or packed audio.
fn is_segment(bytes: &[u8]) -> bool {
    matches!(Kind::of(bytes), Some(Kind::Mp4 | Kind::Transport))
        || bytes.starts_with(b"ID3")
        || bytes.starts_with(&[0x0b, 0x77])
        || matches!(bytes, [0xff, second, ..] if second & 0xe0 == 0xe0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direct::{
        playlist::{self, Playlist},
        target::Policy,
        testing::{Origin, Range, Reply},
    };

    fn relay(origin: &Origin, source: Source) -> Relay {
        let policy = Policy::public().allowing([origin.address]);
        Relay::new(Arc::new(Fetcher::new(policy)), source).unwrap()
    }

    fn film(origin: &Origin, size: u64) -> Source {
        Source::File {
            target: origin.target("/film"),
            size,
            kind: Kind::Mp4,
        }
    }

    fn list(origin: &Origin, count: usize) -> Source {
        let mut text = "#EXTM3U\n".to_owned();
        for index in 0..count {
            let _ = writeln!(text, "#EXTINF:2,\n/s{index}.ts");
        }
        text.push_str("#EXT-X-ENDLIST\n");
        let base = origin.target("/index.m3u8");
        let Playlist::Media(video) =
            playlist::parse(text.as_bytes(), &base, 1080, &Default::default()).unwrap()
        else {
            panic!("a media playlist");
        };
        Source::Playlists { video, sound: None }
    }

    fn get(url: &str, range: Option<u64>) -> (String, Vec<u8>) {
        let rest = url.strip_prefix("http://").unwrap();
        let (address, path) = rest.split_once('/').unwrap();
        let mut socket = TcpStream::connect(address).unwrap();
        // Longer than any test expects to wait.
        let patience = Some(Duration::from_secs(15));
        socket.set_read_timeout(patience).unwrap();
        let range = range.map(|r| format!("Range: bytes={r}-\r\n"));
        let head = format!("GET /{path} HTTP/1.1\r\n{}\r\n", range.unwrap_or_default());
        socket.write_all(head.as_bytes()).unwrap();
        let mut bytes = Vec::new();
        let _ = socket.read_to_end(&mut bytes);
        let end = bytes.windows(4).position(|w| w == b"\r\n\r\n");
        let body = end.map_or(Vec::new(), |end| bytes.split_off(end + 4));
        (String::from_utf8(bytes).unwrap(), body)
    }

    fn packet(tag: u8) -> Vec<u8> {
        let mut bytes = vec![tag; 188];
        bytes[0] = 0x47;
        bytes
    }

    fn near(url: &str, name: &str) -> String {
        format!("{}/{name}", url.rsplit_once('/').unwrap().0)
    }

    fn encrypted_source(origin: &Origin) -> Source {
        let text = b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"/key?access=fixture\"\n#EXTINF:2,\n/clip.ts\n#EXT-X-ENDLIST\n";
        let Playlist::Media(video) = playlist::parse(
            text,
            &origin.target("/index.m3u8"),
            1080,
            &crate::direct::Hls::default().with_aes128(),
        )
        .unwrap() else {
            panic!("expected media")
        };
        Source::Playlists { video, sound: None }
    }

    #[test]
    fn encrypted_hls_seek_requires_new_authorization_and_hides_key_urls() {
        let calls = AtomicUsize::new(0);
        let segment = crate::direct::encrypted::tests::seal(&packet(1));
        let origin = Origin::new(move |path, _| match path {
            "/clip.ts" => Reply::ok(&segment),
            "/key?access=fixture" if calls.fetch_add(1, Ordering::SeqCst) == 0 => {
                Reply::ok(&[7; 16])
            }
            _ => Reply::status(403),
        });
        let relay = relay(&origin, encrypted_source(&origin));
        let first = relay.begin(Duration::ZERO);
        let (_, list) = get(&first.url, None);
        let list = String::from_utf8(list).unwrap();
        assert!(list.contains("0/0.ts"));
        for word in ["KEY", "key", "fixture", "access", "clip", "http:"] {
            assert!(!list.contains(word));
        }
        let old = near(&first.url, "0/0.ts");
        assert_eq!(get(&old, None).1, packet(1));
        let fresh = relay.begin(Duration::ZERO);
        assert!(get(&old, None).0.contains(" 404 "));
        assert!(get(&near(&fresh.url, "0/0.ts"), None).1.is_empty());
        assert_eq!(relay.failure(), Some(Reason::Unavailable));
    }

    #[test]
    fn encrypted_hls_seek_cancels_a_pending_key_without_poisoning_its_successor() {
        let (hit, pending) = mpsc::channel();
        let calls = AtomicUsize::new(0);
        let segment = crate::direct::encrypted::tests::seal(&packet(3));
        let origin = Origin::new(move |path, _| match path {
            "/clip.ts" => Reply::ok(&segment),
            "/key?access=fixture" if calls.fetch_add(1, Ordering::SeqCst) == 0 => {
                hit.send(()).unwrap();
                Reply::hang()
            }
            "/key?access=fixture" => Reply::ok(&[7; 16]),
            _ => Reply::status(403),
        });
        let relay = relay(&origin, encrypted_source(&origin));
        let old = near(&relay.begin(Duration::ZERO).url, "0/0.ts");
        let blocked = thread::spawn(move || get(&old, None));
        pending.recv_timeout(Duration::from_secs(3)).unwrap();
        let fresh = relay.begin(Duration::ZERO);
        assert!(blocked.join().unwrap().1.is_empty());
        assert_eq!(get(&near(&fresh.url, "0/0.ts"), None).1, packet(3));
        assert_eq!(relay.failure(), None);
    }

    #[test]
    fn only_known_names_behind_the_secret_are_served() {
        let origin = Origin::new(|path, _| Reply::ok(&packet(path.as_bytes()[2])));
        let relay = relay(&origin, list(&origin, 3));
        let start = relay.begin(Duration::from_millis(2500));
        assert_eq!(
            (start.demuxer, start.skip),
            ("hls", Duration::from_millis(500))
        );
        let (_, text) = get(&start.url, None);
        let text = String::from_utf8(text).unwrap();
        assert!(!text.contains(&origin.address.port().to_string()));
        assert!(!text.contains("0/0.ts") && text.contains("0/1.ts\n") && text.contains("0/2.ts\n"));
        assert_eq!(get(&near(&start.url, "0/1.ts"), None).1, packet(b'1'));

        let root = format!("http://{}", relay.address);
        for url in [
            format!("{root}/"),
            format!("{root}/1/0.m3u8"),
            near(&start.url, "0/9.ts"),
            near(&start.url, "1.m3u8"),
            near(&start.url, "file"),
            near(&start.url, "../2/0.m3u8"),
            near(&start.url, &origin.target("/s0.ts").to_string()),
        ] {
            assert!(get(&url, None).0.starts_with("HTTP/1.1 404"), "{url}");
        }
    }

    #[test]
    fn a_brief_failure_is_retried_and_a_lasting_one_is_reported() {
        let count = AtomicUsize::new(0);
        let origin = Origin::new(move |path, _| match path {
            "/s0.ts" if count.fetch_add(1, Ordering::SeqCst) < 2 => Reply::status(404),
            "/s0.ts" => Reply::ok(&packet(1)),
            "/s1.ts" => Reply::ok(b"#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1/\n"),
            _ => Reply::status(403),
        });
        let relay = relay(&origin, list(&origin, 3));
        let start = relay.begin(Duration::ZERO);
        assert_eq!(get(&near(&start.url, "0/0.ts"), None).1, packet(1));
        assert_eq!(relay.failure(), None, "a failed look ahead is no failure");
        assert!(get(&near(&start.url, "0/1.ts"), None).0.contains(" 404 "));
        assert_eq!(relay.failure(), Some(Reason::Unsupported));
        let next = relay.begin(Duration::ZERO);
        assert_eq!(relay.failure(), None);
        // The decoder that was replaced gets nothing and reports nothing.
        assert!(get(&near(&start.url, "0/2.ts"), None).0.contains(" 404 "));
        assert_eq!(relay.failure(), None);
        get(&near(&next.url, "0/2.ts"), None);
        assert_eq!(relay.failure(), Some(Reason::Unavailable));
    }

    fn bytes(size: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
        bytes[4..8].copy_from_slice(b"ftyp");
        bytes
    }

    #[test]
    fn a_file_resumes_where_the_connection_broke() {
        let whole = bytes(300_000);
        let served = whole.clone();
        let origin = Origin::new(move |_, range: Range| {
            let mut reply = Reply::ranged(&served, range);
            reply.truncate(100_000);
            reply
        });
        let relay = relay(&origin, film(&origin, 300_000));
        let start = relay.begin(Duration::from_secs(7));
        assert_eq!((start.demuxer, start.skip), ("mov", Duration::from_secs(7)));
        assert_eq!(get(&start.url, None).1, whole);
        let (head, tail) = get(&start.url, Some(250_000));
        assert!(head.contains("Content-Range: bytes 250000-299999/300000"));
        assert_eq!(tail, whole[250_000..]);
        assert_eq!(relay.failure(), None);
    }

    #[test]
    fn a_file_that_changes_is_refused() {
        let origin = Origin::new(|_, range| Reply::ranged(&bytes(1000), range));
        let relay = relay(&origin, film(&origin, 2000));
        get(&relay.begin(Duration::ZERO).url, None);
        assert_eq!(relay.failure(), Some(Reason::Unsupported));
    }

    /// Found by QA: the abandoned fetch kept its place, so the segment was never
    /// asked for again.
    #[test]
    fn a_new_decoder_does_not_wait_for_an_abandoned_segment() {
        let count = AtomicUsize::new(0);
        let whole = packet(1).repeat(20);
        let served = whole.clone();
        let origin = Origin::new(move |_, _| match count.fetch_add(1, Ordering::SeqCst) {
            0 => Reply::ok(&served).trickle(500),
            _ => Reply::ok(&served),
        });
        let relay = relay(&origin, list(&origin, 1));
        let old = near(&relay.begin(Duration::ZERO).url, "0/0.ts");
        let client = thread::spawn(move || get(&old, None));
        while origin.hits().is_empty() {
            thread::sleep(Duration::from_millis(5));
        }
        let begun = Instant::now();
        let new = near(&relay.begin(Duration::ZERO).url, "0/0.ts");
        assert_eq!(get(&new, None).1, whole);
        assert!(begun.elapsed() < Duration::from_secs(1));
        client.join().unwrap();
        thread::sleep(Duration::from_millis(200));
        assert_eq!(relay.failure(), None);
        assert_eq!(get(&new, None).1, whole);
        assert_eq!(
            origin.hits().len(),
            2,
            "the old fetch took the new one's place"
        );
    }

    #[test]
    fn a_trickling_segment_is_asked_for_again() {
        let count = AtomicUsize::new(0);
        let whole = packet(1).repeat(20);
        let served = whole.clone();
        let origin = Origin::new(move |_, _| match count.fetch_add(1, Ordering::SeqCst) {
            0 => Reply::ok(&served).trickle(500),
            _ => Reply::ok(&served),
        });
        let relay = relay(&origin, list(&origin, 1));
        let begun = Instant::now();
        let url = near(&relay.begin(Duration::ZERO).url, "0/0.ts");
        assert_eq!(get(&url, None).1, whole);
        assert!(begun.elapsed() < Duration::from_secs(5));
    }

    /// Found by QA: each abandoned reader of a trickling file kept a place until
    /// no decoder was served.
    #[test]
    fn abandoned_readers_of_a_trickling_file_leave_room() {
        let slow = Arc::new(AtomicBool::new(true));
        let whole = bytes(300_000);
        let (served, now) = (whole.clone(), slow.clone());
        let origin = Origin::new(move |_, range| {
            let reply = Reply::ranged(&served, range);
            match now.load(Ordering::SeqCst) {
                true => reply.trickle(100),
                false => reply,
            }
        });
        let relay = relay(&origin, film(&origin, 300_000));
        let mut clients = Vec::new();
        for index in 1..=3 * MAX_CLIENTS {
            let url = relay.begin(Duration::ZERO).url;
            clients.push(thread::spawn(move || get(&url, None)));
            let end = Instant::now() + Duration::from_secs(2);
            while origin.hits().len() < index {
                assert!(Instant::now() < end, "decoder {index} was not served");
                thread::sleep(Duration::from_millis(2));
            }
        }
        slow.store(false, Ordering::SeqCst);
        let begun = Instant::now();
        assert_eq!(get(&relay.begin(Duration::ZERO).url, None).1, whole);
        assert!(begun.elapsed() < Duration::from_secs(1));
        for client in clients {
            client.join().unwrap();
        }
        let end = Instant::now() + Duration::from_secs(1);
        while relay.shared.active.load(Ordering::SeqCst) > 0 {
            assert!(Instant::now() < end, "abandoned readers are left");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(relay.failure(), None);
    }

    #[test]
    fn dropping_it_ends_stalled_work_promptly() {
        let origin = Origin::new(|_, _| Reply::hang());
        let relay = relay(&origin, list(&origin, 2));
        let start = relay.begin(Duration::ZERO);
        let url = near(&start.url, "0/0.ts");
        let client = thread::spawn(move || get(&url, None));
        while origin.hits().is_empty() {
            thread::sleep(Duration::from_millis(5));
        }
        let shared = Arc::downgrade(&relay.shared);
        let begin = Instant::now();
        drop(relay);
        assert!(begin.elapsed() < Duration::from_secs(1));
        assert_eq!(shared.strong_count(), 0, "a worker is left");
        client.join().unwrap();
    }
}
