//! Bounded HTTP reads that contact only permitted addresses.
use super::{
    Reason,
    target::{Policy, Scheme, Target},
};
use std::{
    io::{self, Read},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use ureq::{
    Agent, Error,
    config::Config,
    http::{StatusCode, Uri, header},
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use zeroize::Zeroizing;

const MAX_REDIRECTS: usize = 5;
/// Longest wait for a name, a connection, or the next bytes.
const QUIET: Duration = Duration::from_secs(3);
/// Even a steadily arriving segment cannot outlive the player's slow-source limit.
const SEGMENT_DEADLINE: Duration = Duration::from_secs(60);
/// A body that brings less than this in `QUIET` of waiting has stalled, even if
/// each byte arrives in time. That is about 11 kbit/s.
const LEAST: usize = 4 * 1024;
/// How long a resource may keep failing.
const GIVE_UP: Duration = Duration::from_secs(10);
const LONGEST_PAUSE: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// Trying again cannot help.
    Final(Reason),
    Temporary,
}

/// Decides how long to wait after each failure of one resource.
#[derive(Default)]
pub struct Retry {
    since: Option<Instant>,
    failures: u32,
}

impl Retry {
    /// The pause before the next attempt, or `None` to give up.
    pub fn pause(&mut self) -> Option<Duration> {
        let since = *self.since.get_or_insert_with(Instant::now);
        let pause = Duration::from_millis(100 << self.failures.min(4)).min(LONGEST_PAUSE);
        self.failures += 1;
        (since.elapsed() + pause < GIVE_UP).then_some(pause)
    }
}

/// Resolves a name and refuses it if any address is not permitted. The checked
/// addresses are the ones that get connected, so a second answer cannot differ.
#[derive(Debug)]
struct Guard {
    policy: Policy,
    names: DefaultResolver,
}

impl Resolver for Guard {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        let found = self.names.resolve(uri, config, timeout)?;
        if found.iter().all(|address| self.policy.permits(*address)) {
            return Ok(found);
        }
        Err(Error::Io(io::ErrorKind::PermissionDenied.into()))
    }
}

/// ureq 3.6 logs the authority at Debug and signed paths at Trace. Never
/// change a library caller's global logger to suppress these messages.
pub(super) fn verbose_http() -> bool {
    log::max_level().min(log::STATIC_MAX_LEVEL) >= log::LevelFilter::Debug
}

pub struct Fetcher {
    agent: Agent,
    /// Never reuse a connection admitted under the sender exception.
    encrypted: Agent,
    stopped: AtomicBool,
    policy: Policy,
    /// When a source last kept up a useful pace. Shared with renewed fetchers.
    useful: Arc<Mutex<Instant>>,
}

/// Fails once a body has nearly stopped. Counts only the time spent waiting for
/// it, so a reader that pauses is not taken for a slow source.
struct Paced<R> {
    body: R,
    waited: Duration,
    count: usize,
    useful: Arc<Mutex<Instant>>,
    /// Since when `fresh` bytes arrived.
    since: Instant,
    fresh: usize,
}

impl<R> Paced<R> {
    /// Notes each `LEAST` bytes that took no longer than `QUIET`.
    fn note(&mut self, count: usize) {
        if self.since.elapsed() > QUIET {
            self.since = Instant::now();
            self.fresh = 0;
        }
        self.fresh += count;
        if self.fresh >= LEAST {
            self.since = Instant::now();
            self.fresh = 0;
            *self.useful.lock().unwrap_or_else(PoisonError::into_inner) = self.since;
        }
    }
}

impl<R: Read> Read for Paced<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let begun = Instant::now();
        let count = self.body.read(buffer)?;
        self.waited += begun.elapsed();
        self.count += count;
        self.note(count);
        if self.waited >= QUIET {
            if count > 0 && self.count < LEAST {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.waited = Duration::ZERO;
            self.count = 0;
        }
        Ok(count)
    }
}

pub struct Opened {
    /// Where redirects ended.
    pub target: Target,
    /// First byte and whole size, if the server honored a range.
    pub partial: Option<(u64, u64)>,
    pub body: Box<dyn Read + Send>,
}

impl Fetcher {
    fn agent(policy: Policy) -> Agent {
        let config = Config::builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            // Never from the environment: a proxy would resolve names itself.
            .proxy(None)
            .user_agent(concat!("openplayd/", env!("CARGO_PKG_VERSION")))
            .max_response_header_size(32 * 1024)
            .timeout_resolve(Some(QUIET))
            .timeout_connect(Some(QUIET))
            .timeout_per_read(Some(QUIET))
            .timeout_per_write(Some(QUIET))
            .build();
        let guard = Guard {
            policy,
            names: DefaultResolver::default(),
        };
        Agent::with_parts(config, DefaultConnector::new(), guard)
    }

    pub fn new(policy: Policy) -> Self {
        Self {
            agent: Self::agent(policy.clone()),
            encrypted: Self::agent(policy.for_encrypted_hls()),
            stopped: AtomicBool::new(false),
            policy,
            useful: Arc::new(Mutex::new(Instant::now())),
        }
    }

    /// Another one with the same policy, which outlives a shutdown of this one.
    pub fn renew(&self) -> Self {
        Self {
            useful: self.useful.clone(),
            ..Self::new(self.policy.clone())
        }
    }

    /// How long nothing has arrived at a useful pace, here or in a renewed one.
    pub fn quiet(&self) -> Duration {
        self.useful
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }

    /// Fails every request in progress and every later one.
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        self.encrypted.clone().shutdown();
        self.agent.clone().shutdown();
    }

    fn active(&self) -> Result<(), Failure> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(Failure::Final(Reason::Unavailable));
        }
        Ok(())
    }

    /// The playlist parser checks origin. Never follow a redirect, accept a
    /// range, or amend a signed query. No cookies, proxy or sender headers.
    fn encrypted_body(
        &self,
        target: &Target,
        deadline: Duration,
        limit: usize,
    ) -> Result<ureq::Body, Failure> {
        self.active()?;
        if verbose_http() || !self.policy.permits_encrypted_transport(target) {
            return Err(Failure::Final(Reason::Denied));
        }
        let response = self
            .encrypted
            .get(target.to_string())
            .header(header::CACHE_CONTROL, "no-cache, no-store")
            .config()
            .timeout_global(Some(deadline))
            .build()
            .call()
            .map_err(failure)?;
        let status = response.status();
        if status.is_redirection() {
            return Err(Failure::Final(Reason::Denied));
        }
        if status != StatusCode::OK {
            return Err(status_failure(status));
        }
        let headers = response.headers();
        if headers.contains_key(header::CONTENT_RANGE)
            || headers.contains_key(header::CONTENT_ENCODING)
            || (headers.contains_key(header::TRANSFER_ENCODING)
                && headers.contains_key(header::CONTENT_LENGTH))
        {
            return Err(Failure::Final(Reason::Unsupported));
        }
        let body = response.into_body();
        if body.content_length().is_some_and(|n| n > limit as u64) {
            return Err(Failure::Final(Reason::TooLarge));
        }
        Ok(body)
    }

    /// One request per segment, even when successive key URLs are identical.
    /// Bound the whole exchange, not just the wait for each of the 16 bytes.
    pub fn read_key(&self, target: &Target) -> Result<Zeroizing<[u8; 16]>, Failure> {
        let body = self.encrypted_body(target, QUIET, 16)?;
        let key = exact_key(body.into_reader())?;
        // Shutdown itself can look like EOF on a close-delimited body.
        self.active()?;
        Ok(key)
    }

    pub fn read_encrypted_segment(
        &self,
        target: &Target,
        limit: usize,
    ) -> Result<Vec<u8>, Failure> {
        let body = self.encrypted_body(target, SEGMENT_DEADLINE, limit)?;
        let bytes = read_limited(self.paced(body), limit)?;
        self.active()?;
        Ok(bytes)
    }

    fn paced(&self, body: ureq::Body) -> Paced<ureq::BodyReader<'static>> {
        Paced {
            body: body.into_reader(),
            waited: Duration::ZERO,
            count: 0,
            useful: self.useful.clone(),
            since: Instant::now(),
            fresh: 0,
        }
    }

    /// Requests `target`, or its bytes from `offset` on, at most `length`.
    pub fn open(
        &self,
        target: &Target,
        range: Option<(u64, Option<u64>)>,
    ) -> Result<Opened, Failure> {
        let mut target = target.clone();
        for _ in 0..=MAX_REDIRECTS {
            if matches!(target.scheme(), Scheme::Sender(_)) {
                return Err(Failure::Final(Reason::Denied));
            }
            let mut request = self.agent.get(target.to_string());
            if let Some((offset, length)) = range {
                let last = length.map(|length| (offset + length - 1).to_string());
                let value = format!("bytes={offset}-{}", last.unwrap_or_default());
                request = request.header(header::RANGE, value);
            }
            let response = request.call().map_err(failure)?;
            let status = response.status();
            let field = |name| response.headers().get(name)?.to_str().ok();
            if status.is_redirection() {
                let next = field(header::LOCATION)
                    .and_then(|place| target.join(place))
                    .ok_or(Failure::Final(Reason::Denied))?;
                if *target.scheme() == Scheme::Https && *next.scheme() != Scheme::Https {
                    return Err(Failure::Final(Reason::Denied));
                }
                target = next;
                continue;
            }
            let partial = match status {
                StatusCode::OK => None,
                StatusCode::PARTIAL_CONTENT if range.is_some() => Some(
                    field(header::CONTENT_RANGE)
                        .and_then(content_range)
                        .ok_or(Failure::Final(Reason::Unsupported))?,
                ),
                _ => return Err(status_failure(status)),
            };
            return Ok(Opened {
                target,
                partial,
                body: Box::new(self.paced(response.into_body())),
            });
        }
        Err(Failure::Final(Reason::Denied))
    }

    /// Reads all of `target`, or exactly the given range of it.
    pub fn read(
        &self,
        target: &Target,
        range: Option<(u64, u64)>,
        limit: usize,
    ) -> Result<(Target, Vec<u8>), Failure> {
        if range.is_some_and(|(_, length)| length > limit as u64) {
            return Err(Failure::Final(Reason::TooLarge));
        }
        let opened = self.open(target, range.map(|(offset, length)| (offset, Some(length))))?;
        if let Some((offset, _)) = range
            && opened.partial.is_none_or(|(first, _)| first != offset)
        {
            return Err(Failure::Final(Reason::Unsupported));
        }
        let bytes = read_limited(opened.body, limit)?;
        if range.is_some_and(|(_, length)| length != bytes.len() as u64) {
            return Err(Failure::Temporary);
        }
        Ok((opened.target, bytes))
    }
}

/// Read directly into the guarded buffer. Probe for trailing bytes even on
/// chunked or close-delimited responses, never allocating from a wire length.
fn exact_key(mut body: impl Read) -> Result<Zeroizing<[u8; 16]>, Failure> {
    let mut key = Zeroizing::new([0; 16]);
    body.read_exact(&mut key[..]).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => Failure::Final(Reason::Unsupported),
        _ => Failure::Temporary,
    })?;
    let mut extra = Zeroizing::new([0]);
    match body.read(&mut extra[..]) {
        Ok(0) => Ok(key),
        Ok(_) => Err(Failure::Final(Reason::TooLarge)),
        Err(_) => Err(Failure::Temporary),
    }
}

fn read_limited(body: impl Read, limit: usize) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    body.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Temporary)?;
    if bytes.len() > limit {
        return Err(Failure::Final(Reason::TooLarge));
    }
    Ok(bytes)
}

fn status_failure(status: StatusCode) -> Failure {
    match status {
        // A missing segment can appear a moment later.
        StatusCode::NOT_FOUND
        | StatusCode::REQUEST_TIMEOUT
        | StatusCode::TOO_EARLY
        | StatusCode::TOO_MANY_REQUESTS => Failure::Temporary,
        status if status.is_server_error() => Failure::Temporary,
        _ => Failure::Final(Reason::Unavailable),
    }
}

/// Never keeps the error, because its text can contain the URL.
fn failure(error: Error) -> Failure {
    match error {
        Error::Io(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            Failure::Final(Reason::Denied)
        }
        Error::Io(_)
        | Error::Timeout(_)
        | Error::HostNotFound
        | Error::ConnectionFailed
        | Error::BodyStalled => Failure::Temporary,
        _ => Failure::Final(Reason::Unavailable),
    }
}

/// First byte and whole size from `bytes first-last/size`.
fn content_range(value: &str) -> Option<(u64, u64)> {
    let (range, size) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = range.split_once('-')?;
    let (first, last, size): (u64, u64, u64) =
        (first.parse().ok()?, last.parse().ok()?, size.parse().ok()?);
    (first <= last && last < size).then_some((first, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direct::testing::{Origin, Reply};
    use std::{sync::Arc, thread};

    fn fetcher(origin: &Origin) -> Fetcher {
        Fetcher::new(Policy::public().allowing([origin.address]))
    }

    fn get(fetcher: &Fetcher, target: &Target) -> Result<Vec<u8>, Failure> {
        fetcher.read(target, None, 1000).map(|(_, bytes)| bytes)
    }

    #[test]
    fn a_key_without_a_declared_length_still_needs_exactly_sixteen_bytes() {
        assert!(exact_key(&[7; 15][..]).is_err());
        assert!(exact_key(&[7; 16][..]).is_ok());
        let mut long = io::repeat(7).take(100);
        assert!(matches!(
            exact_key(&mut long),
            Err(Failure::Final(Reason::TooLarge))
        ));
        assert_eq!(long.limit(), 83);
    }

    #[test]
    fn signed_key_queries_are_opaque_and_expiry_is_checked_on_every_fetch() {
        const SIGNED: &str = "/key?sig=a+b%2Fc%3d=&part=2&part=1&&empty=&raw=?../";
        let expired = AtomicBool::new(false);
        let origin = Origin::new(move |path, range| {
            if path != SIGNED || range.is_some() {
                Reply::status(401)
            } else if expired.swap(true, Ordering::SeqCst) {
                Reply::status(403)
            } else {
                Reply::ok(&[7; 16])
            }
        });
        let fetcher = fetcher(&origin);
        let base = origin.target("/vod/list.m3u8?other=fake");
        let signed = base.join(SIGNED).unwrap();
        let refused = |target: &Target| {
            matches!(
                fetcher.read_key(target),
                Err(Failure::Final(Reason::Unavailable))
            )
        };
        assert!(refused(&origin.target("/key")));
        assert!(fetcher.read_key(&signed).is_ok_and(|key| *key == [7; 16]));
        assert!(refused(&signed));
        assert_eq!(origin.hits().len(), 3);
    }

    #[test]
    fn encrypted_resources_require_a_permitted_transport_and_a_whole_response() {
        let origin = Origin::new(|path, _| match path {
            "/redirect" => Reply::redirect("/full"),
            "/partial" => Reply::ranged(&[1; 32], Some((0, Some(15)))),
            "/cut" => Reply::cut(&[1; 17], 16),
            "/short" => Reply::ok(&[1; 15]),
            "/long" => Reply::ok(&[1; 17]),
            "/empty" => Reply::ok(&[]),
            _ => Reply::ok(&[1; 16]),
        });
        let denied = Fetcher::new(Policy::public());
        let full = origin.target("/full");
        assert!(denied.read_key(&full).is_err());
        assert!(denied.read_encrypted_segment(&full, 16).is_err());
        let fetcher = fetcher(&origin);
        let port = origin.address.port();
        let local = Target::parse(&format!("http://localhost:{port}/full")).unwrap();
        assert!(fetcher.read_key(&local).is_err());
        assert!(fetcher.read_encrypted_segment(&local, 16).is_err());
        assert!(origin.hits().is_empty());
        for path in ["/redirect", "/partial", "/cut"] {
            let target = origin.target(path);
            assert!(fetcher.read_key(&target).is_err());
            assert!(fetcher.read_encrypted_segment(&target, 32).is_err());
        }
        assert_eq!(origin.hits().len(), 6);
        for path in ["/short", "/long", "/empty"] {
            assert!(matches!(
                fetcher.read_key(&origin.target(path)),
                Err(Failure::Final(_))
            ));
        }
        assert!(matches!(
            fetcher.read_encrypted_segment(&full, 15),
            Err(Failure::Final(Reason::TooLarge))
        ));
        assert!(
            fetcher
                .read_encrypted_segment(&full, 16)
                .is_ok_and(|bytes| bytes == [1; 16])
        );
    }

    #[test]
    fn trickling_keys_time_out_and_only_segments_count_towards_playback_progress() {
        let origin = Origin::new(|path, _| match path {
            "/slow" => Reply::ok(&[7; 16]).trickle(0),
            _ => Reply::ok(&[8; LEAST]),
        });
        let fetcher = fetcher(&origin);
        let before = Instant::now();
        assert!(matches!(
            fetcher.read_key(&origin.target("/slow")),
            Err(Failure::Temporary)
        ));
        assert!(*fetcher.useful.lock().unwrap() <= before);
        assert!(
            fetcher
                .read_encrypted_segment(&origin.target("/segment"), LEAST)
                .is_ok()
        );
        assert!(*fetcher.useful.lock().unwrap() > before);
    }

    #[test]
    fn shutdown_interrupts_encrypted_fetches_but_not_the_next_generation() {
        let origin = Origin::new(|path, _| match path {
            "/hang" => Reply::hang(),
            _ => Reply::ok(&[7; 16]),
        });
        let fetcher = Arc::new(fetcher(&origin));
        let next = fetcher.renew();
        let spawn = |key: bool| {
            let fetcher = fetcher.clone();
            let target = origin.target("/hang");
            thread::spawn(move || {
                if key {
                    fetcher.read_key(&target).is_err()
                } else {
                    fetcher.read_encrypted_segment(&target, 16).is_err()
                }
            })
        };
        let (key, segment) = (spawn(true), spawn(false));
        let start = Instant::now();
        while origin.hits().len() < 2 {
            assert!(start.elapsed() < QUIET);
            thread::sleep(Duration::from_millis(5));
        }
        fetcher.shutdown();
        assert!(key.join().unwrap() && segment.join().unwrap());
        assert!(start.elapsed() < Duration::from_secs(2));
        let target = origin.target("/key");
        assert!(fetcher.read_key(&target).is_err());
        assert!(next.read_key(&target).is_ok());
        assert_eq!(origin.hits().len(), 3);
    }

    #[test]
    fn a_denied_address_is_never_contacted() {
        let origin = Origin::new(|_, _| Reply::ok(b"secret"));
        let denied = Fetcher::new(Policy::public());
        let port = origin.address.port();
        for host in [
            "127.0.0.1",
            "localhost",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "2130706433",
        ] {
            let target = Target::parse(&format!("http://{host}:{port}/a")).unwrap();
            let error = get(&denied, &target).unwrap_err();
            assert!(
                matches!(error, Failure::Final(_) | Failure::Temporary) && origin.hits().is_empty(),
                "{host}"
            );
        }
        let error = get(&denied, &origin.target("/a")).unwrap_err();
        assert_eq!(error, Failure::Final(Reason::Denied));
        assert!(origin.hits().is_empty());
        assert_eq!(
            get(&fetcher(&origin), &origin.target("/a")).unwrap(),
            b"secret"
        );
    }

    #[test]
    fn redirects_are_checked_and_counted() {
        let private = Origin::new(|_, _| Reply::ok(b"secret"));
        let hidden = private.target("/x").to_string();
        let origin = Origin::new(move |path, _| match path {
            "/ok" => Reply::redirect("/dir/end?x=1"),
            "/loop" => Reply::redirect("/loop"),
            "/private" => Reply::redirect(&hidden),
            "/scheme" => Reply::redirect("mlhls://localhost/a"),
            "/file" => Reply::redirect("file:///etc/passwd"),
            "/none" => Reply::status(302),
            _ => Reply::ok(b"end"),
        });
        let fetcher = fetcher(&origin);
        let (end, body) = fetcher.read(&origin.target("/ok"), None, 9).unwrap();
        assert_eq!(
            (end, body.as_slice()),
            (origin.target("/dir/end?x=1"), &b"end"[..])
        );
        for path in ["/loop", "/private", "/scheme", "/file", "/none"] {
            let error = get(&fetcher, &origin.target(path)).unwrap_err();
            assert_eq!(error, Failure::Final(Reason::Denied), "{path}");
        }
        assert!(private.hits().is_empty());
        let looped = origin.hits().iter().filter(|hit| *hit == "/loop").count();
        assert_eq!(looped, MAX_REDIRECTS + 1);
    }

    #[test]
    fn sizes_ranges_and_statuses_are_enforced() {
        let origin = Origin::new(|path, range| match path {
            "/404" => Reply::status(404),
            "/403" => Reply::status(403),
            "/500" => Reply::status(500),
            "/short" => Reply::cut(b"0123456789", 4),
            "/plain" => Reply::ok(b"0123456789"),
            _ => Reply::ranged(b"0123456789", range),
        });
        let fetcher = fetcher(&origin);
        let read = |path, range, limit| {
            let result = fetcher.read(&origin.target(path), range, limit);
            result.map(|(_, bytes)| bytes)
        };
        assert_eq!(read("/r", None, 10).unwrap(), b"0123456789");
        assert_eq!(read("/r", Some((3, 4)), 4).unwrap(), b"3456");
        let last = |reason| Err(Failure::Final(reason));
        assert_eq!(read("/r", None, 9), last(Reason::TooLarge));
        assert_eq!(read("/r", Some((0, 5)), 4), last(Reason::TooLarge));
        assert_eq!(read("/plain", Some((3, 4)), 4), last(Reason::Unsupported));
        assert_eq!(read("/403", None, 9), last(Reason::Unavailable));
        for path in ["/404", "/500", "/short"] {
            assert_eq!(read(path, None, 100), Err(Failure::Temporary), "{path}");
        }
    }

    #[test]
    fn only_a_useful_pace_counts() {
        let origin = Origin::new(|path, _| match path {
            "/steady" => Reply::ok(&[7; 8000]).throttle(4000),
            _ => Reply::ok(&[7; 8000]).trickle(3000),
        });
        let first = fetcher(&origin);
        let next = first.renew();
        thread::sleep(Duration::from_millis(200));
        assert!(first.quiet() >= Duration::from_millis(200));
        let read = |path| next.read(&origin.target(path), None, 8000);
        assert!(read("/steady").is_ok());
        assert!(first.quiet() < Duration::from_millis(1500));
        let before = first.quiet();
        let begun = Instant::now();
        assert_eq!(read("/trickle").unwrap_err(), Failure::Temporary);
        let taken = begun.elapsed();
        assert!(first.quiet() >= before + taken);
    }

    #[test]
    fn shutdown_ends_a_stalled_read_at_once() {
        let origin = Origin::new(|_, _| Reply::hang());
        let fetcher = Arc::new(fetcher(&origin));
        let target = origin.target("/a");
        let start = Instant::now();
        let reader = {
            let fetcher = fetcher.clone();
            thread::spawn(move || get(&fetcher, &target))
        };
        while origin.hits().is_empty() {
            thread::sleep(Duration::from_millis(5));
        }
        fetcher.shutdown();
        assert!(reader.join().unwrap().is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(get(&fetcher, &origin.target("/b")).is_err());
        assert_eq!(origin.hits().len(), 1);
    }

    #[test]
    fn retries_end_before_the_deadline() {
        let mut retry = Retry::default();
        let pauses: Vec<_> = (0..6).map_while(|_| retry.pause()).collect();
        assert_eq!(pauses.first(), Some(&Duration::from_millis(100)));
        assert_eq!(pauses.last(), Some(&LONGEST_PAUSE));
        retry.since = Instant::now().checked_sub(GIVE_UP - LONGEST_PAUSE);
        assert_eq!(retry.pause(), None);
    }

    #[test]
    fn content_ranges_are_strict() {
        assert_eq!(content_range("bytes 2-5/10"), Some((2, 10)));
        for value in ["bytes 2-5/*", "bytes 5-2/10", "bytes 2-10/10", "2-5/10", ""] {
            assert_eq!(content_range(value), None, "{value}");
        }
    }
}
