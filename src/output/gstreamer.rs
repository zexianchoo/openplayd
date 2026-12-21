//! Opt-in native video only. The caller initializes GStreamer and supplies a
//! trusted, bounded sink capable of changing state without preroll (`async=false`).
use super::{Format, Frame, Status, VideoSink};
use crate::media::video::Limits;
use gstreamer_app::{
    AppSrc,
    gst::{self, prelude::*},
};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum GstError {
    InvalidLimits,
    Unavailable,
    State,
    Bus,
    Timestamp,
    Oversized,
    Flow,
}

pub struct GstVideo {
    pipeline: gst::Pipeline,
    bus: gst::Bus,
    source: AppSrc,
}

impl GstVideo {
    /// `limits` bounds the appsrc queue independently of the Rust queue.
    /// No automatic selection, device fallback or sender-controlled pipeline.
    pub fn new(output: gst::Element, limits: Limits) -> Result<Self, GstError> {
        if limits.frames == 0 || limits.bytes < 4 {
            return Err(GstError::InvalidLimits);
        }
        let pipeline = gst::Pipeline::new();
        let bus = pipeline.bus().ok_or(GstError::Unavailable)?;
        let source = gst::ElementFactory::make("appsrc")
            .build()
            .map_err(|_| GstError::Unavailable)?
            .downcast::<AppSrc>()
            .map_err(|_| GstError::Unavailable)?;
        source.set_is_live(true);
        source.set_format(gst::Format::Time);
        source.set_block(false);
        source.set_max_buffers(limits.frames as u64);
        source.set_max_bytes(limits.bytes as u64);
        let convert = gst::ElementFactory::make("videoconvert")
            .build()
            .map_err(|_| GstError::Unavailable)?;
        let chain = [source.upcast_ref::<gst::Element>(), &convert, &output];
        pipeline
            .add_many(chain)
            .map_err(|_| GstError::Unavailable)?;
        gst::Element::link_many(chain).map_err(|_| GstError::Unavailable)?;
        let video = Self {
            pipeline,
            bus,
            source,
        };
        video.change(gst::State::Playing)?;
        Ok(video)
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
}

impl VideoSink for GstVideo {
    type Error = GstError;

    fn poll(&mut self) -> Result<(), GstError> {
        if self
            .bus
            .pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos])
            .is_some()
        {
            return Err(GstError::Bus);
        }
        Ok(())
    }

    fn format(&mut self, _: u64, _: Duration, format: Format) -> Result<(), GstError> {
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "RGBA")
            .field("width", i32::from(format.width))
            .field("height", i32::from(format.height))
            .field("framerate", gst::Fraction::new(0, 1))
            .build();
        self.source.set_caps(Some(&caps));
        Ok(())
    }

    fn present(&mut self, frame: &Frame) -> Result<Status, GstError> {
        // appsrc's thresholds alone only signal enough-data when block=false.
        // This is the sole producer, so levels can only fall before the push.
        let bytes = frame.data.len() as u64;
        if bytes > self.source.max_bytes() {
            return Err(GstError::Oversized);
        }
        if self.source.current_level_buffers() >= self.source.max_buffers()
            || self.source.current_level_bytes() > self.source.max_bytes() - bytes
        {
            return Ok(Status::Stalled);
        }
        let pts = gst::ClockTime::try_from(frame.pts).map_err(|_| GstError::Timestamp)?;
        let mut buffer = gst::Buffer::from_slice(frame.data.clone());
        buffer.make_mut().set_pts(pts);
        self.source
            .push_buffer(buffer)
            .map_err(|_| GstError::Flow)?;
        Ok(Status::Accepted)
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), GstError> {
        self.poll()?;
        self.change(if paused {
            gst::State::Paused
        } else {
            gst::State::Playing
        })
    }

    fn reset(&mut self) -> Result<(), GstError> {
        self.poll()?;
        // Flush both queued and in-flight buffers, then restart running time.
        self.change(gst::State::Null)?;
        self.change(gst::State::Playing)
    }

    fn stop(&mut self) -> Result<(), GstError> {
        let pending = self.poll();
        self.change(gst::State::Null)?;
        pending
    }
}

impl Drop for GstVideo {
    fn drop(&mut self) {
        if self.pipeline.current_state() != gst::State::Null {
            let _ = self.pipeline.set_state(gst::State::Null);
        }
    }
}
