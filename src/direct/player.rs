//! Plays one video at a time on its own thread, which is the only one that
//! writes to the outputs. Replacing or stopping a video, or seeking in it, first
//! drops whatever could still produce the old one.
//!
//! Sound is tied to pictures: each picture is written when it is due, then the
//! sound up to just after it. So a stall stops both, and they resume together.
use super::{
    Hls, Notice, Outputs, Reason,
    decoder::{self, Decoder, SAMPLE_BYTES, SAMPLE_RATE},
    fetch::Fetcher,
    relay::Relay,
    source::{self, Host},
    target::{Policy, Target},
};
use crate::{
    mirror::Output,
    output::{
        gain, routing,
        video::{
            Profile,
            stats::{
                Delivery,
                session::{Meter, Observer},
            },
        },
    },
    session::ownership::Route,
    telemetry::{MediaSession, Metrics},
};
use std::{
    io::{self, Write},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Longest time without anything new before playback fails.
const STALL_LIMIT: Duration = Duration::from_secs(12);
/// Longest time without a new picture while the source is slow but keeps sending.
const SLOW_LIMIT: Duration = Duration::from_secs(60);
/// Longest time from the request to a playable source.
const LOAD_LIMIT: Duration = Duration::from_secs(60);
/// How long the sender may take to supply one playlist.
const ANSWER_LIMIT: Duration = Duration::from_secs(10);
/// Sound written ahead of the end of its picture.
const LEAD: u64 = SAMPLE_RATE * 35 / 1000;
/// Sound needed to start.
const RESERVE: usize = SAMPLE_RATE as usize / 5;
/// A picture this late starts a new clock instead of a rush to catch up.
const LATE: Duration = Duration::from_millis(100);
/// How much of the announced length may be missing at the end.
const SHORT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(4);
const IDLE: Duration = Duration::from_millis(250);
/// Longest wait for the player thread to apply a command.
const APPLY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Loading,
    Ready,
    Ended,
    Failed(Reason),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub phase: Phase,
    pub duration: Option<Duration>,
    /// The picture last shown, or the start before there is one.
    pub position: Duration,
    /// New pictures are being shown.
    pub advancing: bool,
    /// The sender wants it to play.
    pub wanted: bool,
    /// Decoded beyond `position`.
    pub buffered: Duration,
    pub stalls: u32,
}

/// Fetches a playlist from the sender. Returns `None` when `wanted` turns false
/// or no answer came by the deadline.
pub trait Ask: Send + Sync {
    fn ask(&self, target: &Target, deadline: Instant, wanted: &dyn Fn() -> bool)
    -> Option<Vec<u8>>;
}

/// A video to play.
pub struct Item {
    pub metrics: Option<Metrics>,
    pub gain: gain::Track,
    pub video: routing::Video,
    pub prepared: Option<Prepared>,
    pub target: Target,
    pub start: Start,
    pub playing: bool,
    pub policy: Policy,
    pub ask: Arc<dyn Ask>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    At(Duration),
    /// Part of the whole length, as older senders say it.
    Fraction(f64),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing is loaded that this could apply to.
    NothingLoaded,
    OutOfRange,
    /// The player is gone or did not react.
    Broken,
}

enum Command {
    Load(Box<Item>),
    Play(bool),
    Seek(Duration),
    Stop,
}

type Envelope = (Command, mpsc::SyncSender<Result<(), Refusal>>);

pub struct Player {
    commands: Mutex<Option<mpsc::Sender<Envelope>>>,
    status: Arc<Mutex<Status>>,
    worker: Option<JoinHandle<()>>,
}

/// Whether to give up, `shown` after the last new picture and `received` after
/// the source last sent at a useful pace.
fn stalled(shown: Duration, received: Duration) -> bool {
    shown.min(received) > STALL_LIMIT || shown > SLOW_LIMIT
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Player {
    pub fn new(
        outputs: Arc<Outputs>,
        hls: Hls,
        profile: Option<Profile>,
        observer: Observer,
    ) -> Self {
        let status = Arc::default();
        let (commands, receiver) = mpsc::channel();
        let engine = Engine {
            observer,
            profile,
            hls,
            outputs,
            status: Arc::clone(&status),
            clip: None,
            video: None,
            sound: None,
        };
        // Without a thread every command reports `Broken`.
        let worker = thread::Builder::new()
            .name("direct player".into())
            .spawn(move || engine.run(&receiver))
            .ok();
        Self {
            commands: Mutex::new(Some(commands)),
            status,
            worker,
        }
    }

    pub fn status(&self) -> Status {
        *lock(&self.status)
    }

    /// Returns once the change is applied.
    fn send(&self, command: Command) -> Result<(), Refusal> {
        let (reply, applied) = mpsc::sync_channel(1);
        lock(&self.commands)
            .as_ref()
            .and_then(|commands| commands.send((command, reply)).ok())
            .ok_or(Refusal::Broken)?;
        applied.recv_timeout(APPLY).unwrap_or(Err(Refusal::Broken))
    }

    /// Replaces the current video. Loading continues in the background.
    pub fn load(&self, item: Item) -> Result<(), Refusal> {
        self.send(Command::Load(Box::new(item)))
    }

    pub fn play(&self, playing: bool) -> Result<(), Refusal> {
        self.send(Command::Play(playing))
    }

    pub fn seek(&self, position: Duration) -> Result<(), Refusal> {
        self.send(Command::Seek(position))
    }

    /// Returns after every fetch, process and output is released.
    pub fn stop(&self) -> Result<(), Refusal> {
        self.send(Command::Stop)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        lock(&self.commands).take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Shared with the thread that loads one video.
struct Load {
    fetcher: Arc<Fetcher>,
    ask: Arc<dyn Ask>,
    cancelled: AtomicBool,
    progress: Mutex<Instant>,
    changed: Condvar,
}

impl Load {
    fn new(policy: Policy, ask: Arc<dyn Ask>) -> Self {
        Self {
            fetcher: Arc::new(Fetcher::new(policy)),
            ask,
            cancelled: AtomicBool::new(false),
            progress: Mutex::new(Instant::now()),
            changed: Condvar::new(),
        }
    }

    fn wanted(&self) -> bool {
        !self.cancelled.load(Ordering::SeqCst)
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.fetcher.shutdown();
        self.changed.notify_all();
    }
}

impl Host for Load {
    fn ask(&self, target: &Target) -> Result<Vec<u8>, Reason> {
        let deadline = Instant::now() + ANSWER_LIMIT;
        self.ask
            .ask(target, deadline, &|| self.wanted())
            .ok_or(Reason::Unavailable)
    }

    fn pause(&self, time: Duration) -> bool {
        let progress = lock(&self.progress);
        drop(
            self.changed
                .wait_timeout_while(progress, time, |_| self.wanted()),
        );
        self.wanted()
    }

    fn progress(&self) {
        *lock(&self.progress) = Instant::now();
    }
}

pub(super) struct Prepared {
    work: Arc<Load>,
    ready: Loaded,
}

struct Loaded {
    description: decoder::Description,
    relay: Relay,
    duration: Duration,
    sound: bool,
    start: Duration,
}

fn load(
    load: &Load,
    target: &Target,
    start: Start,
    outputs: &Outputs,
    hls: &Hls,
    profile: Option<Profile>,
) -> Result<Loaded, Reason> {
    let source = source::load(target, outputs.picture.height, &load.fetcher, load, hls)?;
    let requires_sound =
        matches!(&source, source::Source::Playlists { .. }) && outputs.sound.is_some();
    let relay = Relay::new(load.fetcher.clone(), source).map_err(|_| Reason::Decoder)?;
    let place = |duration: Duration| match start {
        Start::At(position) => position.min(duration),
        Start::Fraction(part) => duration.mul_f64(part.clamp(0.0, 1.0)),
    };
    // Near where it will play, so what this fetches is used again.
    let input = relay.begin(relay.duration().map_or(Duration::ZERO, place));
    // The player's thread limits the time.
    let described = decoder::describe(&outputs.decoder, &input, || {
        load.wanted() && relay.failure().is_none()
    });
    if let Some(reason) = relay.failure() {
        return Err(reason);
    }
    let described = described.ok_or(Reason::Stalled)?;
    load.progress();
    if !described.pictures || (requires_sound && !described.sound) {
        return Err(Reason::Unsupported);
    }
    // Check both the asynchronous load and a competing owner's probe
    // before handing off the relay or opening either output.
    if let Some(profile) = profile {
        use crate::output::video::{renderer::Decoder, stats::Codec};
        if (profile.target().decoder == Decoder::Software || profile.target().color.bt709)
            && described.codec != Some(Codec::H264)
        {
            return Err(Reason::Unsupported);
        }
    }
    let duration = relay
        .duration()
        .or(described.duration)
        .ok_or(Reason::Unsupported)?;
    Ok(Loaded {
        description: described,
        start: place(duration),
        sound: described.sound && outputs.sound.is_some(),
        duration,
        relay,
    })
}

/// Probe without opening either output or changing the current player. Keep
/// the checked relay for commit rather than refetching a different master.
impl Item {
    pub fn prepare(
        &mut self,
        outputs: Arc<Outputs>,
        hls: Hls,
        profile: Option<Profile>,
        grant_deadline: Instant,
    ) -> Result<(), Reason> {
        let work = Arc::new(Load::new(self.policy.clone(), self.ask.clone()));
        let probe = work.clone();
        let (target, start) = (self.target.clone(), self.start);
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let _ = tx.send(load(&probe, &target, start, &outputs, &hls, profile));
            })
            .map_err(|_| Reason::Unavailable)?;
        let limit =
            Duration::from_secs(2).min(grant_deadline.saturating_duration_since(Instant::now()));
        match rx.recv_timeout(limit) {
            Ok(result) => {
                self.prepared = Some(Prepared {
                    work,
                    ready: result?,
                })
            }
            Err(_) => {
                work.cancel();
                return Err(Reason::Unavailable);
            }
        }
        Ok(())
    }
}

struct Clip {
    media: Option<MediaSession>,
    meter: Option<Meter>,
    gain: gain::Track,
    video: routing::Video,
    load: Arc<Load>,
    loading: Option<mpsc::Receiver<Result<Loaded, Reason>>>,
    begun: Instant,
    relay: Option<Relay>,
    has_sound: bool,
    decoder: Option<Decoder>,
    /// Where the decoder started. Its picture `shown` is `shown / rate` later.
    origin: Duration,
    shown: u64,
    /// Samples written or passed over since the decoder started.
    written: u64,
    /// Samples that silence already stood in for.
    owed: u64,
    /// When picture 0 of the decoder was due. `None` while filling up.
    clock: Option<Instant>,
    /// Show one picture although paused, after a seek.
    still: bool,
    /// When something new was last shown or asked for.
    progress: Instant,
    /// When the decoder last had room for more pictures.
    hungry: Instant,
    /// A decoder that ended early is replaced after this.
    retry: Option<Instant>,
    /// Decoders in a row that showed nothing.
    fruitless: u32,
    /// Trying again after a failure. A few more pictures are not a recovery yet.
    trial: bool,
    /// Seek that arrived while loading.
    pending: Option<Duration>,
}

impl Drop for Clip {
    fn drop(&mut self) {
        self.load.cancel();
        // The decoder reads from the relay.
        self.decoder = None;
        self.relay = None;
    }
}

struct Engine {
    observer: Observer,
    profile: Option<Profile>,
    hls: Hls,
    outputs: Arc<Outputs>,
    status: Arc<Mutex<Status>>,
    clip: Option<Clip>,
    video: Option<Output>,
    sound: Option<Output>,
}

impl Engine {
    fn run(mut self, commands: &mpsc::Receiver<Envelope>) {
        let mut wait = IDLE;
        loop {
            match commands.recv_timeout(wait) {
                Ok((command, reply)) => {
                    let _ = reply.send(self.apply(command));
                    // Apply everything that is waiting before starting a decoder,
                    // so only the last of several seeks costs anything.
                    while let Ok((command, reply)) = commands.try_recv() {
                        let _ = reply.send(self.apply(command));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            wait = match self.step() {
                Ok(wait) => wait,
                Err(reason) => {
                    self.fail(reason);
                    IDLE
                }
            };
        }
    }

    fn update(&self, change: impl FnOnce(&mut Status)) {
        change(&mut lock(&self.status));
    }

    fn status(&self) -> Status {
        *lock(&self.status)
    }

    fn fail(&mut self, reason: Reason) {
        self.clip = None;
        // A frozen picture must not stay on the screen.
        self.video = None;
        self.sound = None;
        self.update(|status| {
            *status = Status {
                phase: Phase::Failed(reason),
                position: status.position,
                ..Status::default()
            }
        });
        (self.outputs.notice)(Notice::Failed(reason));
    }

    fn apply(&mut self, command: Command) -> Result<(), Refusal> {
        match command {
            Command::Load(item) => self.load(*item),
            Command::Stop => {
                let active = self.clip.take().is_some();
                self.video = None;
                self.sound = None;
                self.update(|status| *status = Status::default());
                if active {
                    (self.outputs.notice)(Notice::Stopped);
                }
                Ok(())
            }
            Command::Play(playing) => {
                let clip = self.clip.as_mut().ok_or(Refusal::NothingLoaded)?;
                if lock(&self.status).wanted != playing {
                    clip.clock = None;
                    clip.progress = Instant::now();
                }
                self.update(|status| {
                    status.wanted = playing;
                    status.advancing &= playing;
                });
                Ok(())
            }
            Command::Seek(position) => {
                let clip = self.clip.as_mut().ok_or(Refusal::NothingLoaded)?;
                if let Some(duration) = lock(&self.status).duration
                    && position > duration
                {
                    return Err(Refusal::OutOfRange);
                }
                clip.progress = Instant::now();
                if clip.relay.is_none() {
                    clip.pending = Some(position);
                    return Ok(());
                }
                // A profiled output may have pictures or delayed sound in
                // its own pipe. Retire both before acknowledging the seek.
                if self.profile.is_some() {
                    self.video = None;
                    self.sound = None;
                }
                clip.restart(position);
                if let Some(media) = &mut clip.media {
                    media.set_active(true);
                }
                clip.still = true;
                clip.fruitless = 0;
                clip.trial = false;
                self.update(|status| {
                    status.phase = Phase::Ready;
                    status.advancing = false;
                    status.buffered = Duration::ZERO;
                });
                Ok(())
            }
        }
    }

    fn load(&mut self, item: Item) -> Result<(), Refusal> {
        self.clip = None;
        // A surface can outlive a clip, but its writer and any queued samples
        // carry the old generation. Reopen both adapters for the new one.
        self.video = None;
        self.sound = None;
        let (sender, loading) = mpsc::sync_channel(1);
        let shared = if let Some(Prepared { work, ready }) = item.prepared {
            sender.send(Ok(ready)).map_err(|_| Refusal::Broken)?;
            // Keep the relay's original progress clock and cancellation handle.
            work
        } else {
            let shared = Arc::new(Load::new(item.policy, item.ask));
            let hls = self.hls.clone();
            let profile = self.profile;
            let (work, outputs) = (shared.clone(), self.outputs.clone());
            thread::Builder::new()
                .spawn(move || {
                    let _ = sender.send(load(
                        &work,
                        &item.target,
                        item.start,
                        &outputs,
                        &hls,
                        profile,
                    ));
                })
                .map_err(|_| Refusal::Broken)?;
            shared
        };
        self.clip = Some(Clip {
            media: item.metrics.as_ref().map(|m| m.media(Route::Direct)),
            meter: self.profile.map(|p| Meter::new(p, self.observer.clone())),
            gain: item.gain,
            video: item.video,
            load: shared,
            loading: Some(loading),
            begun: Instant::now(),
            relay: None,
            has_sound: false,
            decoder: None,
            origin: Duration::ZERO,
            shown: 0,
            written: 0,
            owed: 0,
            clock: None,
            still: false,
            progress: Instant::now(),
            hungry: Instant::now(),
            retry: None,
            fruitless: 0,
            trial: false,
            pending: None,
        });
        self.update(|status| {
            *status = Status {
                phase: Phase::Loading,
                wanted: item.playing,
                position: match item.start {
                    Start::At(position) => position,
                    Start::Fraction(_) => Duration::ZERO,
                },
                ..Status::default()
            }
        });
        (self.outputs.notice)(Notice::Loading);
        Ok(())
    }

    /// Does what is due and returns how long nothing else will be.
    fn step(&mut self) -> Result<Duration, Reason> {
        let status = self.status();
        // Between writes, this is how a closed window is noticed.
        for output in [&mut self.video, &mut self.sound].into_iter().flatten() {
            output.flush().map_err(|_| Reason::Output)?;
        }
        let Some(clip) = &mut self.clip else {
            return Ok(IDLE);
        };
        if clip.loading.is_some() {
            return self.loading();
        }
        if status.phase != Phase::Ready {
            return Ok(IDLE);
        }
        if !status.wanted && !clip.still {
            clip.progress = Instant::now();
            return Ok(IDLE);
        }
        // Data that arrives counts only while pictures are what is missing. After a
        // failure, only pictures show that the source is back.
        if clip.decoder.as_ref().is_none_or(|d| !d.level().full) {
            clip.hungry = Instant::now();
        }
        let shown = clip.progress.elapsed();
        let received = match clip.trial {
            true => shown,
            false => clip.load.fetcher.quiet().max(clip.hungry.elapsed()),
        };
        if stalled(shown, received) {
            return Err(match clip.relay.as_ref().and_then(Relay::failure) {
                Some(reason) => reason,
                None => Reason::Stalled,
            });
        }
        if clip.decoder.is_none() {
            if clip.retry.is_some_and(|at| Instant::now() < at) {
                return Ok(POLL);
            }
            clip.start(&self.outputs, self.profile)?;
            self.open_outputs()?;
        }
        self.present(status)
    }

    fn loading(&mut self) -> Result<Duration, Reason> {
        let Some(clip) = &mut self.clip else {
            return Ok(IDLE);
        };
        let Some(loading) = &clip.loading else {
            return Ok(IDLE);
        };
        let loaded = match loading.try_recv() {
            Ok(result) => result?,
            Err(mpsc::TryRecvError::Disconnected) => return Err(Reason::Decoder),
            Err(mpsc::TryRecvError::Empty) => {
                let quiet = lock(&clip.load.progress).elapsed();
                let quiet = quiet.min(clip.load.fetcher.quiet());
                if quiet > STALL_LIMIT || clip.begun.elapsed() > LOAD_LIMIT {
                    return Err(Reason::Stalled);
                }
                return Ok(POLL);
            }
        };
        if let Some(meter) = &clip.meter {
            meter.source(loaded.description.codec, loaded.description.millifps);
        }
        clip.loading = None;
        clip.has_sound = loaded.sound;
        clip.relay = Some(loaded.relay);
        let start = clip.pending.take().unwrap_or(loaded.start);
        let start = start.min(loaded.duration);
        clip.restart(start);
        // Show where it is, even if it was loaded paused.
        clip.still = true;
        clip.progress = Instant::now();
        self.update(|status| {
            status.phase = Phase::Ready;
            status.duration = Some(loaded.duration);
            status.position = start;
        });
        self.open_outputs()?;
        // Enable once per item. Reopening writers on seek must preserve gain.
        if loaded.sound
            && let Some(clip) = &self.clip
        {
            clip.gain.enable();
        }
        (self.outputs.notice)(Notice::Ready);
        Ok(Duration::ZERO)
    }

    fn open_outputs(&mut self) -> Result<(), Reason> {
        let clip = self.clip.as_ref().ok_or(Reason::Output)?;
        if self.video.is_none() {
            self.video = Some(
                clip.video
                    .open(&self.outputs.video)
                    .map_err(|_| Reason::Output)?,
            );
        }
        if clip.has_sound
            && self.sound.is_none()
            && let Some(open) = &self.outputs.sound
        {
            self.sound = Some(open().map_err(|_| Reason::Output)?);
        }
        Ok(())
    }

    fn present(&mut self, status: Status) -> Result<Duration, Reason> {
        let rate = u64::from(self.outputs.picture.rate);
        let (Some(clip), Some(video)) = (&mut self.clip, &mut self.video) else {
            return Err(Reason::Output);
        };
        let Some(decoder) = &mut clip.decoder else {
            return Ok(POLL);
        };
        let level = decoder.level();
        let at = |pictures: u64| Duration::from_nanos(pictures * 1_000_000_000 / rate);
        let samples = |pictures: u64| pictures * SAMPLE_RATE / rate;

        if level.pictures == 0
            && level.pictures_done
            && (level.sound_done && level.sound == 0 || !status.wanted)
        {
            let duration = status.duration.unwrap_or_default();
            let reached = clip.origin + at(clip.shown);
            let failure = clip.relay.as_ref().and_then(Relay::failure);
            match (failure, decoder.ended()) {
                (None, None) if level.sound_done => return Ok(POLL),
                // Paused on a last picture, with sound left.
                (None, None) => {}
                (None, Some(true)) => {
                    if reached + SHORT < duration {
                        return Err(Reason::Decoder);
                    }
                }
                (Some(reason), _) if reason != Reason::Unavailable => return Err(reason),
                (failure, _) => {
                    clip.fruitless = if clip.shown == 0 {
                        clip.fruitless + 1
                    } else {
                        0
                    };
                    if failure.is_none() && clip.fruitless >= 3 {
                        return Err(Reason::Decoder);
                    }
                    clip.again(reached.min(duration));
                    self.update(|status| status.advancing = false);
                    return Ok(POLL);
                }
            }
            clip.decoder = None;
            clip.still = false;
            clip.clock = None;
            if let Some(media) = &mut clip.media {
                media.set_active(false);
            }
            self.update(|status| {
                status.phase = Phase::Ended;
                status.position = duration;
                status.advancing = false;
                status.buffered = Duration::ZERO;
            });
            (self.outputs.notice)(Notice::Ended);
            return Ok(IDLE);
        }
        // FFmpeg skips a segment that it cannot get, so whatever it decodes next
        // is from after the gap.
        match clip.relay.as_ref().and_then(Relay::failure) {
            None => {}
            Some(Reason::Unavailable) => {
                clip.again(clip.origin + at(clip.shown));
                self.update(|status| status.advancing = false);
                return Ok(POLL);
            }
            Some(reason) => return Err(reason),
        }

        let now = Instant::now();
        let quiet = !clip.has_sound || level.sound_done || level.full;
        let picture_ready = level.pictures > 0 || level.pictures_done;
        let Some(clock) = clip.clock else {
            let enough = level.pictures >= 3 || level.full || level.pictures_done;
            if !(enough && (quiet || level.sound >= RESERVE)) {
                return Ok(POLL);
            }
            // Sound for pictures already shown is late. Skip it.
            let past = samples(clip.shown).saturating_sub(clip.written);
            let skipped = decoder.sound(past as usize).len() / SAMPLE_BYTES;
            clip.written += past;
            clip.owed += past - skipped as u64;
            clip.clock = Some(now - at(clip.shown));
            return Ok(Duration::ZERO);
        };
        let due = clock + at(clip.shown);
        if now < due {
            return Ok((due - now).min(IDLE));
        }
        let target = samples(clip.shown + 1) + LEAD;
        let missing = target.saturating_sub(clip.written) + clip.owed;
        if !picture_ready || !(quiet || level.sound as u64 >= missing) {
            if now - due > LATE / 2 {
                clip.clock = None;
                self.update(|status| {
                    status.advancing = false;
                    status.stalls += 1;
                    status.buffered = Duration::ZERO;
                });
                (self.outputs.notice)(Notice::Buffering);
            }
            return Ok(POLL);
        }
        if let Some(picture) = decoder.picture() {
            let metrics = clip.media.as_ref().map(|m| &m.metrics);
            if !submit(video, &picture, metrics)? {
                decoder.put_back(picture);
                if now - due > LATE {
                    clip.clock = None;
                    self.update(|status| status.advancing = false);
                }
                return Ok(POLL);
            }
            if let (Some(meter), Some(profile)) = (&clip.meter, self.profile) {
                meter.picture(self.outputs.picture, profile.target().decoder);
            }
        }
        if now - due > LATE {
            clip.clock = Some(now - at(clip.shown));
        }
        clip.shown += 1;
        clip.fruitless = 0;
        if !clip.trial || clip.shown >= rate {
            clip.progress = now;
            clip.trial = false;
        }
        clip.still = false;
        if status.wanted
            && clip.has_sound
            && let Some(sound) = &mut self.sound
        {
            // Drop what silence already replaced.
            let late = decoder.sound(clip.owed as usize).len() / SAMPLE_BYTES;
            clip.owed -= late as u64;
            let wanted = target.saturating_sub(clip.written) as usize;
            let mut bytes = decoder.sound(wanted);
            let got = bytes.len() / SAMPLE_BYTES;
            if !level.sound_done {
                bytes.resize(wanted * SAMPLE_BYTES, 0);
                clip.owed += (wanted - got) as u64;
            }
            clip.written += wanted as u64;
            if !bytes.is_empty() {
                clip.gain
                    .write(sound, &mut bytes)
                    .map_err(|_| Reason::Output)?;
                if let Some(media) = &clip.media {
                    media.metrics.pcm(bytes.len());
                }
            }
        }
        let position = clip.origin + at(clip.shown - 1);
        let buffered = at(level.pictures.saturating_sub(1) as u64);
        self.update(|status| {
            let duration = status.duration.unwrap_or_default();
            status.position = position.min(duration);
            status.advancing = status.wanted;
            status.buffered = buffered;
        });
        Ok(Duration::ZERO)
    }
}

/// A blocked picture is put back, not dropped. A short write is terminal
/// because it would shift every later picture. Not all outputs have a profile.
fn submit(
    video: &mut dyn Write,
    picture: &[u8],
    metrics: Option<&Metrics>,
) -> Result<bool, Reason> {
    let delivery = match video.write(picture) {
        Ok(count) if count == picture.len() => Delivery::Submitted,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
        _ => Delivery::Dropped,
    };
    if let Some(metrics) = metrics {
        metrics.video(delivery);
    }
    if delivery == Delivery::Dropped {
        return Err(Reason::Output);
    }
    Ok(true)
}

impl Clip {
    /// Discards everything decoded, and continues at `position`.
    fn restart(&mut self, position: Duration) {
        self.decoder = None;
        self.origin = position;
        self.shown = 0;
        self.written = 0;
        self.owed = 0;
        self.clock = None;
        self.retry = None;
    }

    /// As [`Clip::restart`], after a failure.
    fn again(&mut self, position: Duration) {
        self.restart(position);
        self.retry = Some(Instant::now() + Duration::from_millis(300));
        self.trial = true;
    }

    fn start(&mut self, outputs: &Outputs, profile: Option<Profile>) -> Result<(), Reason> {
        let relay = self.relay.as_ref().ok_or(Reason::Decoder)?;
        let input = relay.begin(self.origin);
        let decoder = Decoder::start(
            &outputs.decoder,
            &input,
            outputs.picture,
            self.has_sound,
            profile,
        );
        self.decoder = Some(decoder.map_err(|_| Reason::Decoder)?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_direct_load_failure_ends_before_notice_and_only_once() {
        // A sender-only playlist never reaches a resolver, relay or decoder.
        struct Absent;
        impl Ask for Absent {
            fn ask(&self, _: &Target, _: Instant, _: &dyn Fn() -> bool) -> Option<Vec<u8>> {
                None
            }
        }
        let metrics = Metrics::default();
        let reader = metrics.clone();
        let (send, recv) = mpsc::channel();
        let outputs = Outputs {
            picture: crate::direct::Picture {
                width: 2,
                height: 2,
                rate: 1,
            },
            decoder: Default::default(),
            policy: Policy::default(),
            sound: None,
            video: Box::new(|| panic!("unexpected output")),
            notice: Box::new(move |notice| {
                send.send((notice, reader.snapshot().direct.active))
                    .unwrap()
            }),
        };
        let player = Player::new(Arc::new(outputs), Hls::default(), None, Default::default());
        player
            .load(Item {
                metrics: Some(metrics.clone()),
                gain: gain::Track::new(Default::default()),
                video: Default::default(),
                prepared: None,
                target: Target::parse("mlhls://localhost/private-test.m3u8").unwrap(),
                start: Start::At(Duration::ZERO),
                playing: true,
                policy: Policy::default(),
                ask: Arc::new(Absent),
            })
            .unwrap();
        assert_eq!(recv.recv_timeout(APPLY).unwrap(), (Notice::Loading, 1));
        assert_eq!(
            recv.recv_timeout(APPLY).unwrap(),
            (Notice::Failed(Reason::Unavailable), 0)
        );
        player.stop().unwrap();
        let s = metrics.snapshot();
        assert_eq!((s.direct.starts_total, s.direct.ends_total), (1, 1));
        assert_eq!(s.video_frames_submitted_total, 0);
        assert!(!metrics.prometheus().contains("private-test"));
    }

    #[test]
    fn telemetry_retries_are_neither_drops_nor_submissions() {
        let metrics = crate::telemetry::Metrics::default();
        let mut sink = Vec::new();
        let picture = [42; 6];
        assert!(submit(&mut sink, &picture, Some(&metrics)).unwrap());
        assert_eq!(sink, picture);
        let mut short = [0; 4];
        assert_eq!(
            submit(&mut short.as_mut_slice(), &picture, Some(&metrics)),
            Err(Reason::Output)
        );
        struct Busy;
        impl Write for Busy {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::WouldBlock.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        assert!(!submit(&mut Busy, &picture, Some(&metrics)).unwrap());
        let s = metrics.snapshot();
        assert_eq!(
            (s.video_frames_submitted_total, s.video_frames_dropped_total),
            (1, 1)
        );
    }

    #[test]
    fn a_slow_source_gets_more_time_but_not_forever() {
        let after =
            |shown, received| stalled(Duration::from_secs(shown), Duration::from_secs(received));
        assert!(!after(12, 12) && after(13, 13), "dead or trickling");
        assert!(!after(13, 1) && !after(60, 0), "slow");
        assert!(after(61, 0), "never a picture");
        assert!(!after(1, 40), "playing what was fetched before");
    }
}
