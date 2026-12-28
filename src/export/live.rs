//! One nonblocking queue per selected output. A channel belongs to a single
//! generation and is never reattached to another session.
use super::{
    avc::{Capture, units},
    files::Destination,
    *,
};
use std::{
    net::SocketAddr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
};

#[derive(Default)]
pub struct Options {
    pub recording: Option<String>,
    pub dacp: Option<Dacp>,
    #[cfg(feature = "artwork")]
    pub artwork: Option<String>,
    #[cfg(feature = "artwork")]
    pub metadata: Option<String>,
    pub audio_dump: Option<(String, Option<u32>)>,
    pub video_dump: Option<(String, Option<u32>)>,
    pub audio_rtp: Option<(SocketAddr, u8)>,
    pub video_rtp: Option<(SocketAddr, u8)>,
    pub limits: Limits,
}
/// Validated, operator-owned destinations. No sockets or files until admission.
pub struct Exports {
    #[cfg(feature = "artwork")]
    tracks: Option<Arc<Snapshots>>,
    routes: Vec<Route>,
    report: Arc<dyn Fn(Error) + Send + Sync>,
}
enum Route {
    Control(Snapshots),
    Record(Destination),
    Dump(Destination, DumpKind, Option<u32>),
    Rtp(SocketAddr, u8, u32, bool),
}
impl Exports {
    pub fn new(
        path: &Path,
        options: Options,
        report: impl Fn(Error) + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let mut routes = vec![];
        let limits = options.limits;
        limits.validate()?;
        if let Some(base) = options.recording {
            routes.push(Route::Record(Destination::new(path, &base, limits)?))
        }
        for (setting, kind) in [
            (options.audio_dump, DumpKind::Audio),
            (options.video_dump, DumpKind::H264),
        ] {
            if let Some((base, count)) = setting {
                if count == Some(0) {
                    return Err(Error::Invalid);
                }
                routes.push(Route::Dump(
                    Destination::new(path, &base, limits)?,
                    kind,
                    count,
                ))
            }
        }
        if let (Some((a, _)), Some((v, _))) = (options.audio_rtp, options.video_rtp)
            && a == v
        {
            return Err(Error::Invalid);
        }
        for (setting, video) in [(options.audio_rtp, false), (options.video_rtp, true)] {
            if let Some((target, pt)) = setting {
                Forwarder::validate(target, pt, limits.bytes)?;
                routes.push(Route::Rtp(target, pt, limits.bytes, video))
            }
        }
        if let Some(control) = options.dacp {
            routes.push(Route::Control(Snapshots::new(
                path,
                None,
                None,
                Some(control),
                limits,
            )?));
        }
        #[cfg(feature = "artwork")]
        let tracks = if options.artwork.is_some() || options.metadata.is_some() {
            Some(Arc::new(Snapshots::new(
                path,
                options.artwork.as_deref(),
                options.metadata.as_deref(),
                None,
                limits,
            )?))
        } else {
            None
        };
        #[cfg(feature = "artwork")]
        let any_files = tracks.is_some();
        #[cfg(not(feature = "artwork"))]
        let any_files = false;
        if routes.is_empty() && !any_files {
            return Err(Error::Invalid);
        }
        Ok(Self {
            routes,
            report: Arc::new(report),
            #[cfg(feature = "artwork")]
            tracks,
        })
    }
    #[cfg(feature = "artwork")]
    pub fn track_files(&self) -> Option<Arc<Snapshots>> {
        self.tracks.clone()
    }
    pub fn exports_control(&self) -> bool {
        self.routes
            .iter()
            .any(|route| matches!(route, Route::Control(_)))
    }
    /// Call only after an authorized session has negotiated owned clear media.
    pub fn start(&self, source: Source) -> Result<Tap, Error> {
        let generation = source.generation()?;
        let mut workers = vec![];
        for route in &self.routes {
            if matches!(source, Source::OwnedAudio(_))
                && matches!(
                    route,
                    Route::Dump(_, DumpKind::H264, _) | Route::Rtp(_, _, _, true)
                )
            {
                continue;
            }
            let result = route.open(source, generation).and_then(|(sink, mask)| {
                Worker::spawn(sink, generation, mask, self.report.clone())
            });
            match result {
                Ok(worker) => workers.push(worker),
                Err(e) => (self.report)(e),
            }
        }
        Ok(Tap { source, workers })
    }
}
const VIDEO: u8 = 1;
const ENCODED: u8 = 2;
const PCM: u8 = 4;
const CONTROL: u8 = 8;
enum Sink {
    Control(Box<Current>),
    Record(Box<Capture>),
    Dump(Dump),
    Rtp(Forwarder),
}
impl Route {
    fn open(&self, source: Source, g: u64) -> Result<(Sink, u8), Error> {
        Ok(match self {
            Self::Control(plan) => (Sink::Control(Box::new(plan.start(source)?)), CONTROL),
            Self::Record(dest) => (
                Sink::Record(Box::new(Capture::new(
                    Recorder::start(source, dest.clone()),
                    g,
                ))),
                VIDEO | ENCODED,
            ),
            Self::Dump(dest, kind, count) => (
                Sink::Dump(Dump::start(source, dest.clone(), *kind, *count)),
                if *kind == DumpKind::Audio {
                    ENCODED
                } else {
                    VIDEO
                },
            ),
            Self::Rtp(addr, pt, limit, video) => (
                Sink::Rtp(Forwarder::new(source, *addr, *pt, *limit)?),
                if *video { VIDEO } else { PCM },
            ),
        })
    }
}
#[derive(Clone, Copy)]
enum Unit {
    Video(u32, bool),
    Eld,
    Alac([u8; 24], u32),
    Pcm(u32),
    Control(usize),
}
impl Sink {
    fn apply(&mut self, g: u64, unit: Unit, data: &[u8]) -> Result<(), Error> {
        match (self, unit) {
            (Self::Control(current), Unit::Control(n)) => {
                let (id, remote) = data.split_at_checked(n).ok_or(Error::Invalid)?;
                current.control(
                    g,
                    std::str::from_utf8(id).unwrap_or_default(),
                    std::str::from_utf8(remote).unwrap_or_default(),
                )
            }
            (Self::Record(r), Unit::Video(time, _)) => r.video(time, data),
            (Self::Record(r), Unit::Eld) => r.eld(data),
            (Self::Record(r), Unit::Alac(cookie, n)) => r.alac(cookie, n, data),
            (Self::Dump(d), Unit::Eld) => d.packet(g, Encoding::Aac, data),
            (Self::Dump(d), Unit::Alac(..)) => d.packet(g, Encoding::Alac, data),
            (Self::Dump(d), Unit::Video(..)) => units(data).try_for_each(|u| d.nal(g, u)),
            (Self::Rtp(r), Unit::Pcm(time)) => r.pcm(g, time, data),
            (Self::Rtp(r), Unit::Video(time, frame)) => {
                let mut nals = units(data).peekable();
                while let Some(u) = nals.next() {
                    r.nal(
                        g,
                        Codec::H264,
                        time,
                        frame && nals.peek().is_none(),
                        u.get(4..).ok_or(Error::Invalid)?,
                    )?
                }
                Ok(())
            }
            _ => Err(Error::Invalid),
        }
    }
    fn finish(self) -> Result<(), Error> {
        match self {
            Self::Control(c) => c.finish(),
            Self::Record(r) => r.finish(),
            Self::Dump(d) => d.finish(),
            Self::Rtp(_) => Ok(()),
        }
    }
}

/// Feed only the current generation. Dropping joins every selected worker.
pub struct Tap {
    source: Source,
    workers: Vec<Worker>,
}
impl Tap {
    fn submit(&self, mask: u8, unit: Unit, data: &[u8]) {
        for worker in &self.workers {
            if worker.mask & mask != 0 {
                worker.push(unit, data)
            }
        }
    }
    pub fn control(&self, g: u64, id: &str, remote: &str) -> Result<(), Error> {
        self.source.check(g)?;
        if id.is_empty() || remote.is_empty() || id.len() > 16 || remote.len() > 10 {
            self.submit(CONTROL, Unit::Control(0), &[0]);
            return Err(Error::Invalid);
        }
        self.submit(
            CONTROL,
            Unit::Control(id.len()),
            &[id.as_bytes(), remote.as_bytes()].concat(),
        );
        Ok(())
    }
    pub fn alac(&self, g: u64, cookie: [u8; 24], duration: u32, data: &[u8]) -> Result<(), Error> {
        self.source.check(g)?;
        if !matches!(self.source, Source::OwnedAudio(_)) {
            return Err(Error::Excluded);
        }
        self.submit(ENCODED, Unit::Alac(cookie, duration), data);
        Ok(())
    }
    pub fn pcm(&self, g: u64, time: u32, data: &[u8]) -> Result<(), Error> {
        self.source.check(g)?;
        self.submit(PCM, Unit::Pcm(time), data);
        Ok(())
    }
    /// Four-byte Annex B start codes, sender timestamp in seconds with 32 fractional bits.
    pub fn picture(&self, g: u64, ntp: u64, frame: bool, data: &[u8]) -> Result<(), Error> {
        self.source.check(g)?;
        if !matches!(self.source, Source::OwnedMirror(_)) {
            return Err(Error::Excluded);
        }
        let time = ((u128::from(ntp) * 90000 + (1 << 31)) >> 32) as u32;
        self.submit(VIDEO, Unit::Video(time, frame), data);
        Ok(())
    }
    pub fn eld(&self, g: u64, data: &[u8]) -> Result<(), Error> {
        self.source.check(g)?;
        if !matches!(self.source, Source::OwnedMirror(_)) {
            return Err(Error::Excluded);
        }
        self.submit(ENCODED, Unit::Eld, data);
        Ok(())
    }
}

#[derive(Default)]
struct Capacity {
    bytes: AtomicUsize,
    count: AtomicUsize,
    failed: AtomicBool,
}
impl Capacity {
    fn reserve(&self, n: usize) -> bool {
        if n == 0
            || n > MAX_UNIT
            || self
                .count
                .try_update(Ordering::AcqRel, Ordering::Relaxed, |v| {
                    (v < 4).then_some(v + 1)
                })
                .is_err()
        {
            return false;
        }
        if self
            .bytes
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |v| {
                (v + n <= MAX_UNIT).then_some(v + n)
            })
            .is_err()
        {
            self.count.fetch_sub(1, Ordering::Release);
            return false;
        }
        true
    }
    fn release(&self, n: usize) {
        self.bytes.fetch_sub(n, Ordering::Release);
        self.count.fetch_sub(1, Ordering::Release);
    }
}
struct Worker {
    mask: u8,
    tx: Option<SyncSender<(Unit, Vec<u8>)>>,
    capacity: Arc<Capacity>,
    join: Option<JoinHandle<()>>,
}
impl Worker {
    fn spawn(
        mut sink: Sink,
        g: u64,
        mask: u8,
        report: Arc<dyn Fn(Error) + Send + Sync>,
    ) -> Result<Self, Error> {
        let (tx, rx) = sync_channel::<(Unit, Vec<u8>)>(4);
        let capacity = Arc::new(Capacity::default());
        let state = capacity.clone();
        let join = thread::Builder::new().spawn(move || {
            let run = || -> Result<(), Error> {
                for (unit, bytes) in rx {
                    if state.failed.load(Ordering::Acquire) {
                        return Err(Error::Limit);
                    }
                    sink.apply(g, unit, &bytes)?;
                    state.release(bytes.len())
                }
                if state.failed.load(Ordering::Acquire) {
                    return Err(Error::Limit);
                }
                sink.finish()
            };
            if let Err(e) = run() {
                state.failed.store(true, Ordering::Release);
                report(e)
            }
        })?;
        Ok(Self {
            mask,
            tx: Some(tx),
            capacity,
            join: Some(join),
        })
    }
    fn push(&self, unit: Unit, data: &[u8]) {
        let Some(tx) = &self.tx else { return };
        if self.capacity.failed.load(Ordering::Acquire) {
            return;
        }
        if !self.capacity.reserve(data.len()) || tx.try_send((unit, data.to_vec())).is_err() {
            self.capacity.failed.store(true, Ordering::Release);
            // A too-large first unit can fail reservation while the worker is
            // asleep on an empty channel. Wake it to cancel immediately.
            let _ = tx.try_send((unit, Vec::new()));
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stalled_route_never_exceeds_either_bound() {
        let c = Capacity::default();
        assert!(c.reserve(MAX_UNIT));
        assert!(!c.reserve(1));
        c.release(MAX_UNIT);
        for _ in 0..4 {
            assert!(c.reserve(12))
        }
        assert!(!c.reserve(1));
        assert_eq!(c.bytes.load(Ordering::Acquire), 48);
        assert_eq!(c.count.load(Ordering::Acquire), 4);
    }
}
