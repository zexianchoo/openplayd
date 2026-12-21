//! Optional native A/V. Initialize GStreamer and supply trusted bounded sinks
//! that can change state without preroll (`async=false`). No device selection.
use super::{AudioOutput, Format, Frame, Status, VideoSink};
use crate::media::{AudioFrame, Config, video::Limits};
use gstreamer_app::{
    AppSrc,
    gst::{self, prelude::*},
};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum GstError {
    InvalidLimits,
    InvalidPcm,
    Unavailable,
    State,
    Bus,
    Timestamp,
    Oversized,
    Flow,
}

// Each stream has exactly one producer. The native budgets are independent
// of Rust's queues and the caller-supplied sink's own capacity.
struct Pipe {
    pipeline: gst::Pipeline,
    bus: gst::Bus,
    source: AppSrc,
}

impl Pipe {
    fn new(
        output: gst::Element,
        buffers: u64,
        bytes: u64,
        caps: Option<gst::Caps>,
    ) -> Result<Self, GstError> {
        if buffers == 0 || bytes == 0 {
            return Err(GstError::InvalidLimits);
        }
        let pipeline = gst::Pipeline::new();
        let bus = pipeline.bus().ok_or(GstError::Unavailable)?;
        let source = gst::ElementFactory::make("appsrc")
            .build()
            .map_err(|_| GstError::Unavailable)?
            .downcast::<AppSrc>()
            .map_err(|_| GstError::Unavailable)?;
        // The owner schedules buffers, so appsrc need not be a live source.
        // A live base source unlocks asynchronously on pause and can still be
        // flushing on the first post-resume write, even after PLAYING is acked.
        source.set_is_live(false);
        source.set_format(gst::Format::Time);
        source.set_block(false);
        source.set_max_buffers(buffers);
        source.set_max_bytes(bytes);
        let mut chain = vec![source.clone().upcast::<gst::Element>()];
        if let Some(caps) = caps {
            source.set_caps(Some(&caps));
        } else {
            chain.push(
                gst::ElementFactory::make("videoconvert")
                    .build()
                    .map_err(|_| GstError::Unavailable)?,
            );
        }
        chain.push(output);
        pipeline
            .add_many(&chain)
            .map_err(|_| GstError::Unavailable)?;
        gst::Element::link_many(&chain).map_err(|_| GstError::Unavailable)?;
        let pipe = Self {
            pipeline,
            bus,
            source,
        };
        pipe.change(gst::State::Playing)?;
        Ok(pipe)
    }

    // Nonblocking appsrc signals enough-data but does not enforce limits.
    // No other producer can increase these levels between check and push.
    fn fits(&self, len: usize) -> Result<bool, GstError> {
        let available = self
            .source
            .max_bytes()
            .checked_sub(len as u64)
            .ok_or(GstError::Oversized)?;
        Ok(
            self.source.current_level_buffers() < self.source.max_buffers()
                && self.source.current_level_bytes() <= available,
        )
    }
    fn push(&self, mut buffer: gst::Buffer, pts: Duration) -> Result<(), GstError> {
        let pts = gst::ClockTime::try_from(pts).map_err(|_| GstError::Timestamp)?;
        buffer.make_mut().set_pts(pts);
        self.source
            .push_buffer(buffer)
            .map_err(|_| GstError::Flow)?;
        Ok(())
    }
    fn change(&self, state: gst::State) -> Result<(), GstError> {
        self.pipeline
            .set_state(state)
            .map_err(|_| GstError::State)?;
        let (result, actual, _) = self.pipeline.state(gst::ClockTime::from_mseconds(500));
        if result.is_err() || actual != state {
            return Err(GstError::State);
        }
        Ok(())
    }
    fn poll(&self) -> Result<(), GstError> {
        if self
            .bus
            .pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos])
            .is_some()
        {
            return Err(GstError::Bus);
        }
        Ok(())
    }
    fn set_paused(&self, paused: bool) -> Result<(), GstError> {
        self.poll()?;
        self.change(if paused {
            gst::State::Paused
        } else {
            gst::State::Playing
        })
    }
    fn reset(&self) -> Result<(), GstError> {
        self.poll()?;
        self.change(gst::State::Null)?;
        self.change(gst::State::Playing)
    }
    fn stop(&self) -> Result<(), GstError> {
        let pending = self.poll();
        self.change(gst::State::Null)?;
        pending
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        if self.pipeline.current_state() != gst::State::Null {
            let _ = self.pipeline.set_state(gst::State::Null);
        }
    }
}

/// Clear, interleaved signed 16-bit little-endian PCM only. The sink must
/// accept these caps. No decoding, resampling or device fallback is performed.
pub struct GstAudio {
    pipe: Pipe,
    rate: u32,
    stride: usize,
}
impl GstAudio {
    /// Use the RTP clock rate as the PCM sample rate. `max_packets` and
    /// `max_bytes` also independently bound the appsrc queue.
    pub fn new(output: gst::Element, config: Config, channels: u8) -> Result<Self, GstError> {
        let rate = i32::try_from(config.clock_rate).map_err(|_| GstError::InvalidPcm)?;
        if rate == 0 || !matches!(channels, 1 | 2) {
            return Err(GstError::InvalidPcm);
        }
        let stride = usize::from(channels) * 2;
        if config.max_bytes < stride {
            return Err(GstError::InvalidLimits);
        }
        let caps = gst::Caps::builder("audio/x-raw")
            .field("format", "S16LE")
            .field("layout", "interleaved")
            .field("rate", rate)
            .field("channels", i32::from(channels))
            .build();
        let pipe = Pipe::new(
            output,
            u64::from(config.max_packets),
            config.max_bytes as u64,
            Some(caps),
        )?;
        Ok(Self {
            pipe,
            rate: config.clock_rate,
            stride,
        })
    }
}
impl AudioOutput<GstError> for GstAudio {
    fn validate_rate(&self, rate: u32) -> Result<(), GstError> {
        if rate != self.rate {
            return Err(GstError::InvalidPcm);
        }
        Ok(())
    }
    fn poll(&mut self) -> Result<(), GstError> {
        self.pipe.poll()
    }
    fn submit(&mut self, frame: AudioFrame) -> Result<Option<AudioFrame>, GstError> {
        let len = frame.payload.len();
        if len == 0 || !len.is_multiple_of(self.stride) {
            return Err(GstError::InvalidPcm);
        }
        if !self.pipe.fits(len)? {
            return Ok(Some(frame));
        }
        let samples = (len / self.stride) as u128;
        let ns = u64::try_from(samples * 1_000_000_000 / u128::from(self.rate))
            .map_err(|_| GstError::Timestamp)?;
        if ns == u64::MAX {
            return Err(GstError::Timestamp);
        }
        let mut buffer = gst::Buffer::from_slice(frame.payload);
        buffer
            .make_mut()
            .set_duration(gst::ClockTime::from_nseconds(ns));
        self.pipe.push(buffer, frame.playout)?;
        Ok(None)
    }
    fn set_paused(&mut self, paused: bool) -> Result<(), GstError> {
        self.pipe.set_paused(paused)
    }
    fn reset(&mut self) -> Result<(), GstError> {
        self.pipe.reset()
    }
    fn stop(&mut self) -> Result<(), GstError> {
        self.pipe.stop()
    }
}

pub struct GstVideo(Pipe);
impl GstVideo {
    pub fn new(output: gst::Element, limits: Limits) -> Result<Self, GstError> {
        if limits.bytes < 4 {
            return Err(GstError::InvalidLimits);
        }
        Pipe::new(output, limits.frames as u64, limits.bytes as u64, None).map(Self)
    }
}
impl VideoSink for GstVideo {
    type Error = GstError;
    fn poll(&mut self) -> Result<(), GstError> {
        self.0.poll()
    }
    fn format(&mut self, _: u64, _: Duration, format: Format) -> Result<(), GstError> {
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "RGBA")
            .field("width", i32::from(format.width))
            .field("height", i32::from(format.height))
            .field("framerate", gst::Fraction::new(0, 1))
            .build();
        self.0.source.set_caps(Some(&caps));
        Ok(())
    }
    fn present(&mut self, frame: &Frame) -> Result<Status, GstError> {
        if !self.0.fits(frame.data.len())? {
            return Ok(Status::Stalled);
        }
        self.0
            .push(gst::Buffer::from_slice(frame.data.clone()), frame.pts)?;
        Ok(Status::Accepted)
    }
    fn set_paused(&mut self, paused: bool) -> Result<(), GstError> {
        self.0.set_paused(paused)
    }
    fn reset(&mut self) -> Result<(), GstError> {
        self.0.reset()
    }
    fn stop(&mut self) -> Result<(), GstError> {
        self.0.stop()
    }
}
