//! Single-owner clear A/V pipeline for an authorized session. Capture the
//! generation at ingress, serialize commands and poll even without new input.
//! PTS zero is the first RTP timestamp and the start of each generation.
use super::{
    Audio, AudioFrame, AudioSink, Clock, Config, DropReason, RtpPacket, Stats,
    video::{self, Format, Fragment, Limits, Progress, Video},
};
use crate::output::{AudioOutput, Frame, Status, VideoSink};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    InvalidAudioConfig,
    Audio(DropReason),
    AudioFull,
    AudioOutput(E),
    BothOutputs(E, video::Error<E>),
    Video(video::Error<E>),
    Closed,
}

#[derive(Debug)]
pub struct Step {
    /// Sequence accepted by the audio sink on this poll.
    pub audio: Option<u16>,
    /// A due frame is still queued. Retry on a later poll.
    pub audio_stalled: bool,
    pub video: Progress,
}

// M4 writes as soon as reordering completes, not necessarily at playout.
// The owner reserves space across this queue AND M4 before each admission.
#[derive(Default)]
struct Ready {
    first: Option<Duration>,
    frames: VecDeque<AudioFrame>,
    bytes: usize,
}

impl AudioSink for RefCell<Ready> {
    fn write(&mut self, mut frame: AudioFrame) {
        let ready = self.get_mut();
        frame.playout = frame
            .playout
            .saturating_sub(*ready.first.get_or_insert(frame.playout));
        ready.bytes += frame.payload.len();
        ready.frames.push_back(frame);
    }
}

impl Ready {
    fn take_due(&mut self, now: Duration) -> Option<AudioFrame> {
        let frame = self.frames.pop_front_if(|f| f.playout <= now)?;
        self.bytes -= frame.payload.len();
        Some(frame)
    }
}

// Keep M5's format ordering, asynchronous error polling and stalled head.
// A future frame is not backpressure from the actual consumer.
struct Timed<V> {
    sink: V,
    position: Cell<Duration>,
    early: bool,
}

impl<V: VideoSink> VideoSink for Timed<V> {
    type Error = V::Error;
    fn poll(&mut self) -> Result<(), Self::Error> {
        self.early = false;
        self.sink.poll()
    }
    fn format(
        &mut self,
        generation: u64,
        pts: Duration,
        format: Format,
    ) -> Result<(), Self::Error> {
        self.sink.format(generation, pts, format)
    }
    fn present(&mut self, frame: &Frame) -> Result<Status, Self::Error> {
        if frame.pts > self.position.get() {
            self.early = true;
            return Ok(Status::Stalled);
        }
        self.sink.present(frame)
    }
    fn set_paused(&mut self, paused: bool) -> Result<(), Self::Error> {
        self.sink.set_paused(paused)
    }
    fn reset(&mut self) -> Result<(), Self::Error> {
        self.sink.reset()
    }
    fn stop(&mut self) -> Result<(), Self::Error> {
        self.sink.stop()
    }
}

/// Either a synchronous M4 sink or a fallible, bounded audio output.
pub struct Av<'a, A: AudioOutput<V::Error>, V: VideoSink> {
    clock: &'a dyn Clock,
    epoch: Duration,
    paused_at: Option<Duration>,
    config: Config,
    audio: Audio<'a, RefCell<Ready>>,
    output: Option<A>,
    video: Video<Timed<V>>,
}

impl<'a, A: AudioOutput<V::Error>, V: VideoSink> Av<'a, A, V> {
    pub fn new(
        clock: &'a dyn Clock,
        audio: A,
        video: V,
        config: Config,
        limits: Limits,
    ) -> Result<Self, Error<V::Error>> {
        let reorder =
            Audio::new(clock, RefCell::default(), config).map_err(|_| Error::InvalidAudioConfig)?;
        audio
            .validate_rate(config.clock_rate)
            .map_err(Error::AudioOutput)?;
        let timed = Timed {
            sink: video,
            position: Cell::default(),
            early: false,
        };
        Ok(Self {
            clock,
            epoch: clock.now(),
            paused_at: None,
            config,
            audio: reorder,
            output: Some(audio),
            video: Video::new(timed, limits).map_err(Error::Video)?,
        })
    }
    pub fn generation(&self) -> u64 {
        self.video.generation()
    }
    pub fn audio_sink(&self) -> Option<&A> {
        self.output.as_ref()
    }
    pub fn video_sink(&self) -> &V {
        &self.video.sink().sink
    }
    pub fn audio_stats(&self) -> &Stats {
        self.audio.stats()
    }
    pub fn audio_queued(&self) -> (usize, usize) {
        let (packets, bytes) = self.audio.queued();
        let ready = self.audio.sink().borrow();
        (packets + ready.frames.len(), bytes + ready.bytes)
    }
    pub fn video_queued(&self) -> Limits {
        self.video.queued()
    }
    fn open(&self) -> Result<(), Error<V::Error>> {
        if self.output.is_none() {
            Err(Error::Closed)
        } else {
            Ok(())
        }
    }
    pub fn push_audio(
        &mut self,
        generation: u64,
        packet: RtpPacket<'_>,
    ) -> Result<(), Error<V::Error>> {
        self.open()?;
        if generation != self.generation() {
            return Err(Error::Audio(DropReason::StaleGeneration));
        }
        let (count, bytes) = self.audio_queued();
        if count >= usize::from(self.config.max_packets)
            || packet.payload.len() > self.config.max_bytes - bytes
        {
            return Err(Error::AudioFull);
        }
        self.audio.push(generation, packet).map_err(Error::Audio)
    }
    pub fn push_video(&mut self, part: Fragment<'_>) -> Result<(), Error<V::Error>> {
        self.open()?;
        self.video.push(part).map_err(Error::Video)
    }
    /// At most one submission per stream. Check both buses even while paused.
    pub fn poll(&mut self) -> Result<Step, Error<V::Error>> {
        self.audio_command(|sink| sink.poll())?;
        let position = self
            .paused_at
            .unwrap_or_else(|| self.clock.now())
            .saturating_sub(self.epoch);
        self.video.sink().position.set(position);
        let progress = self.video.pump().map_err(|e| self.terminal(e))?;
        let video = if self.video.sink().early {
            Progress::Idle
        } else {
            progress
        };
        let mut step = Step {
            audio: None,
            audio_stalled: false,
            video,
        };
        if self.paused_at.is_some() {
            return Ok(step);
        }
        self.audio.poll();
        let due = self.audio.sink().borrow_mut().take_due(position);
        if let Some(frame) = due {
            let seq = frame.sequence;
            if let Some(pending) = self.audio_command(|sink| sink.submit(frame))? {
                let mut ready = self.audio.sink().borrow_mut();
                ready.bytes += pending.payload.len();
                ready.frames.push_front(pending);
                step.audio_stalled = true;
            } else {
                step.audio = Some(seq);
            }
        }
        Ok(step)
    }
    pub fn set_paused(&mut self, paused: bool) -> Result<(), Error<V::Error>> {
        self.open()?;
        if paused == self.paused_at.is_some() {
            return Ok(());
        }
        self.audio_command(|sink| sink.set_paused(paused))?;
        self.video
            .set_paused(paused)
            .map_err(|e| self.terminal(e))?;
        let now = self.clock.now();
        if let Some(start) = self.paused_at.take() {
            self.epoch = self.epoch.saturating_add(now.saturating_sub(start));
        } else {
            self.paused_at = Some(now);
        }
        Ok(())
    }
    /// Discard without draining, even if a reorder deadline already elapsed.
    /// On success return the new, unpaused generation for both ingress paths.
    pub fn flush(&mut self) -> Result<u64, Error<V::Error>> {
        self.audio_command(|sink| sink.reset())?;
        self.video.reset().map_err(|e| self.terminal(e))?;
        self.discard_audio();
        self.epoch = self.clock.now();
        self.paused_at = None;
        Ok(self.generation())
    }
    fn discard_audio(&mut self) {
        self.audio.flush();
        self.audio.sink().replace(Ready::default());
    }
    fn terminal(&mut self, error: video::Error<V::Error>) -> Error<V::Error> {
        if let Err(Error::AudioOutput(audio)) = self.close() {
            return Error::BothOutputs(audio, error);
        }
        Error::Video(error)
    }
    fn audio_command<T>(
        &mut self,
        run: impl FnOnce(&mut A) -> Result<T, V::Error>,
    ) -> Result<T, Error<V::Error>> {
        let sink = self.output.as_mut().ok_or(Error::Closed)?;
        run(sink).map_err(|error| match self.close() {
            Err(Error::Video(video) | Error::BothOutputs(_, video)) => {
                Error::BothOutputs(error, video)
            }
            _ => Error::AudioOutput(error),
        })
    }
    pub fn close(&mut self) -> Result<(), Error<V::Error>> {
        let audio = if let Some(mut output) = self.output.take() {
            self.discard_audio();
            output.stop()
        } else {
            Ok(())
        };
        match (audio, self.video.close()) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(e), Ok(())) => Err(Error::AudioOutput(e)),
            (Ok(()), Err(e)) => Err(Error::Video(e)),
            (Err(a), Err(v)) => Err(Error::BothOutputs(a, v)),
        }
    }
}

impl<A: AudioOutput<V::Error>, V: VideoSink> Drop for Av<'_, A, V> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
