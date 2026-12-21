//! T5 specification-only replay. Tone bursts are fixture markers, not audio output.
use openplayd::{
    media::video::{Error, Format, Fragment, Limits, Progress, Video},
    output::{Frame, Status, VideoSink},
};
use std::{cell::Cell, convert::Infallible, time::Duration};

const FPS: u64 = 10;
const START: u64 = 10 * FPS;
const END: u64 = START + 1800 * FPS;
const BLOCK: u64 = 600 * FPS;
const RESUME: u64 = BLOCK + 2 * FPS;

#[derive(Default)]
struct Probe {
    now: Cell<Duration>,
    tone: Cell<Option<Duration>>,
    blocked: Cell<bool>,
    paused: bool,
    stopped: bool,
    generation: u64,
    format: Option<Format>,
    last: Option<u64>,
    errors: Vec<Duration>,
    recovery: Option<Duration>,
}

impl Probe {
    // One cycle of a synthetic square wave. The test presents this marker
    // directly, without an audio pipeline, even when video is interrupted.
    fn tone(&self, at: Duration, samples: &[i16]) {
        assert!(samples.windows(2).any(|s| s[0] > 0 && s[1] < 0));
        self.tone.set(Some(at));
    }
}

impl VideoSink for Probe {
    type Error = Infallible;

    fn format(&mut self, generation: u64, _: Duration, format: Format) -> Result<(), Self::Error> {
        assert_eq!(generation, self.generation);
        self.format = Some(format);
        Ok(())
    }

    fn present(&mut self, frame: &Frame) -> Result<Status, Self::Error> {
        assert!(!self.paused && !self.stopped);
        assert_eq!(frame.generation, self.generation);
        assert_eq!(self.format.as_ref(), Some(&frame.format));
        if self.blocked.get() {
            return Ok(Status::Stalled);
        }
        let n = frame.sequence;
        assert!(self.last.is_none_or(|prev| prev < n));
        if self.last != n.checked_sub(1) || n == 0 {
            assert!(frame.sync);
        }
        self.last = Some(n);
        assert_eq!(frame.pts, Duration::from_millis(n * 100));
        let observed = self.now.get();
        if self.generation == 1 && self.recovery.is_none() {
            self.recovery = Some(observed - Duration::from_secs(RESUME / FPS));
        }
        // A white first bar flashes once per second against an ideal tone grid.
        if frame.data[..4] == [255; 4] && n >= START {
            assert!(n.is_multiple_of(FPS));
            let tone = self.tone.take().unwrap();
            assert_eq!(tone, frame.pts);
            self.errors.push(observed.abs_diff(tone));
        }
        Ok(Status::Accepted)
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), Self::Error> {
        self.paused = paused;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Self::Error> {
        self.generation += 1;
        self.format = None;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), Self::Error> {
        self.stopped = true;
        Ok(())
    }
}

fn bars(n: u64) -> [u8; 12] {
    let mut rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
    if n.is_multiple_of(FPS) {
        rgba[..4].fill(255);
    }
    rgba
}

fn replay(impaired: bool) {
    let limits = Limits {
        frames: 20,
        bytes: 240,
    };
    let mut video = Video::new(Probe::default(), limits).unwrap();
    let mut seed = 42_u32;
    let mut lost = 0;
    let mut rejected = 0;
    for n in 0..END {
        if n.is_multiple_of(FPS) {
            video
                .sink()
                .tone(Duration::from_secs(n / FPS), &[256, 256, -256, -256]);
        }
        let blocked = impaired && (BLOCK..RESUME).contains(&n);
        video.sink().blocked.set(blocked);
        if impaired && n == RESUME {
            assert_eq!(video.queued().frames, 20);
            video.reset().unwrap();
            assert_eq!(video.queued().frames, 0);
        }
        // Lose one frame per hundred. Frames 43 and 44 must wait for sync 45.
        if impaired && n % 100 == 42 {
            lost += 1;
            continue;
        }
        let width = if n < 900 * FPS { 2 } else { 3 };
        let result = video.push(Fragment {
            generation: video.generation(),
            sequence: n,
            pts: Duration::from_millis(n * 100),
            format: Format { width, height: 1 },
            sync: n.is_multiple_of(5),
            offset: 0,
            data: &bars(n)[..usize::from(width) * 4],
        });
        let queued = video.queued();
        assert!(queued.frames <= 20 && queued.bytes <= 240);
        if impaired && matches!(n % 100, 43 | 44) {
            assert!(matches!(result, Err(Error::NeedSync)));
            rejected += 1;
            continue;
        }
        result.unwrap();
        if n == 50 {
            video.set_paused(true).unwrap();
            assert!(video.sink().paused);
            video.pump().unwrap();
            assert_eq!(video.sink().last, Some(49));
            video.set_paused(false).unwrap();
        }
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let delay = match (impaired, n) {
            (false, _) => 16,
            (true, BLOCK | RESUME) => 0,
            _ => u64::from(seed % 61),
        };
        video.sink().now.set(Duration::from_millis(n * 100 + delay));
        let progress = video.pump().unwrap();
        if blocked {
            assert_eq!(progress, Progress::Stalled);
        } else {
            assert_eq!(progress, Progress::Presented);
            assert_eq!(video.sink().last, Some(n));
        }
    }
    video.close().unwrap();
    let sink = video.sink();
    assert!(sink.stopped);
    assert_eq!(video.queued().bytes, 0);
    let mut samples = sink.errors.clone();
    samples.sort_unstable();
    let misses = 1800 - samples.len();
    let p95 = samples[(samples.len() * 95).div_ceil(100) - 1];
    eprintln!(
        "simulated impaired={impaired} p95={p95:?} misses={misses} lost={lost} rejected={rejected} recovery={:?} stopped=true",
        sink.recovery
    );
    if impaired {
        assert_eq!((lost, rejected, misses), (END / 100, END / 50, 2));
        assert!(sink.recovery.unwrap() <= Duration::from_millis(60));
    } else {
        assert_eq!(misses, 0);
        assert!(p95 <= Duration::from_millis(80));
    }
}

#[test]
fn thirty_minutes_after_warmup() {
    replay(false);
}

#[test]
fn seeded_jitter_one_percent_loss_and_two_second_stall() {
    replay(true);
}
