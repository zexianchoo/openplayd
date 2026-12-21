//! Single-owner, clock-independent clear video delivery. The caller supplies
//! generation-relative presentation times and decides when to pump the sink.
use super::mirror::Queue;
use crate::output::{Status, VideoSink};
use std::time::Duration;

/// Tightly packed RGBA8 is the only supported fixture format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub width: u16,
    pub height: u16,
}

impl Format {
    pub(super) fn bytes(self) -> usize {
        (usize::from(self.width) * usize::from(self.height)).saturating_mul(4)
    }
}

/// Fragments are contiguous and repeat the same metadata. Sequence numbers
/// increase by one per frame without wrapping within a generation.
#[derive(Clone, Copy, Debug)]
pub struct Fragment<'a> {
    pub generation: u64,
    pub sequence: u64,
    pub pts: Duration,
    pub format: Format,
    pub sync: bool,
    pub offset: usize,
    pub data: &'a [u8],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub frames: usize,
    pub bytes: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    InvalidLimits,
    InvalidFragment,
    TooLarge,
    Late,
    NeedSync,
    Full,
    GenerationExhausted,
    Closed,
    Sink(E),
    SinkAndStop(E, E),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    Idle,
    Stalled,
    /// Accepted by the sink, not proof of physical display.
    Presented,
}

pub struct Video<S: VideoSink> {
    sink: S,
    limits: Limits,
    queue: Queue,
    generation: u64,
    late_drops: u64,
    announced: Option<Format>,
    paused: bool,
    closed: bool,
}

impl<S: VideoSink> Video<S> {
    pub fn new(sink: S, limits: Limits) -> Result<Self, Error<S::Error>> {
        if limits.frames == 0 || limits.bytes < 4 {
            return Err(Error::InvalidLimits);
        }
        Ok(Self {
            sink,
            limits,
            queue: Queue::default(),
            generation: 0,
            late_drops: 0,
            announced: None,
            paused: false,
            closed: false,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn late_drops(&self) -> u64 {
        self.late_drops
    }
    pub fn sink(&self) -> &S {
        &self.sink
    }

    /// Includes the full reservation for an incomplete frame.
    pub fn queued(&self) -> Limits {
        self.queue.usage()
    }

    /// Reject the incoming frame on overload, never evict an accepted frame.
    pub fn push(&mut self, part: Fragment<'_>) -> Result<(), Error<S::Error>> {
        self.ensure_open()?;
        let result = if part.generation == self.generation {
            self.queue.push(part, self.limits)
        } else {
            Err(Error::Late)
        };
        if matches!(result, Err(Error::Late)) {
            self.late_drops = self.late_drops.saturating_add(1);
        }
        result
    }

    /// Poll errors even while paused or empty. Never retry a stalled write in a loop.
    pub fn pump(&mut self) -> Result<Progress, Error<S::Error>> {
        self.ensure_open()?;
        self.try_pump().map_err(|e| self.fail(e))
    }

    fn try_pump(&mut self) -> Result<Progress, S::Error> {
        self.sink.poll()?;
        let Some(frame) = self.queue.front().filter(|_| !self.paused) else {
            return Ok(Progress::Idle);
        };
        if self.announced != Some(frame.format) {
            self.sink
                .format(frame.generation, frame.pts, frame.format)?;
            self.announced = Some(frame.format);
        }
        if self.sink.present(frame)? == Status::Stalled {
            return Ok(Progress::Stalled);
        }
        self.queue.pop();
        Ok(Progress::Presented)
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<(), Error<S::Error>> {
        self.ensure_open()?;
        if paused != self.paused {
            self.sink.set_paused(paused).map_err(|e| self.fail(e))?;
            self.paused = paused;
        }
        Ok(())
    }

    /// Begin a fresh, unpaused timeline only after the sink has flushed.
    pub fn reset(&mut self) -> Result<(), Error<S::Error>> {
        self.ensure_open()?;
        let next = self
            .generation
            .checked_add(1)
            .ok_or(Error::GenerationExhausted)?;
        self.sink.reset().map_err(|e| self.fail(e))?;
        self.queue = Queue::default();
        self.announced = None;
        self.paused = false;
        self.generation = next;
        Ok(())
    }

    fn ensure_open(&self) -> Result<(), Error<S::Error>> {
        if self.closed {
            Err(Error::Closed)
        } else {
            Ok(())
        }
    }

    fn fail(&mut self, error: S::Error) -> Error<S::Error> {
        match self.stop() {
            Ok(()) => Error::Sink(error),
            Err(stop) => Error::SinkAndStop(error, stop),
        }
    }

    fn stop(&mut self) -> Result<(), S::Error> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.queue = Queue::default();
        self.sink.stop()
    }

    pub fn close(&mut self) -> Result<(), Error<S::Error>> {
        self.stop().map_err(Error::Sink)
    }
}

impl<S: VideoSink> Drop for Video<S> {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
