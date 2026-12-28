//! Paired sink boundaries. No device is selected by the probe.
use crate::media::{AudioFrame, AudioSink, video::Format};
use std::time::Duration;

pub mod gain;
#[cfg(feature = "artwork")]
pub mod now_playing;
mod null;
pub mod routing;
pub use null::NullVideo;

/// Fallible output for the paired owner, sharing its video error type.
/// A stalled submission returns the original frame without consuming it.
pub trait AudioOutput<E> {
    fn validate_rate(&self, _rate: u32) -> Result<(), E> {
        Ok(())
    }
    fn poll(&mut self) -> Result<(), E> {
        Ok(())
    }
    fn submit(&mut self, frame: AudioFrame) -> Result<Option<AudioFrame>, E>;
    fn set_paused(&mut self, _paused: bool) -> Result<(), E> {
        Ok(())
    }
    fn reset(&mut self) -> Result<(), E> {
        Ok(())
    }
    fn stop(&mut self) -> Result<(), E> {
        Ok(())
    }
}

// Existing M4 sinks finish synchronously and have no downstream queue.
impl<E, A: AudioSink> AudioOutput<E> for A {
    fn submit(&mut self, frame: AudioFrame) -> Result<Option<AudioFrame>, E> {
        self.write(frame);
        Ok(None)
    }
}

#[derive(Debug)]
pub struct Frame {
    pub generation: u64,
    pub sequence: u64,
    pub pts: Duration,
    pub format: Format,
    pub sync: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Accepted,
    /// No data consumed. Retry the same frame on a later pump.
    Stalled,
}

/// Synchronous commands must acknowledge success or return an error. Data
/// submission must not block on capacity. Reset must discard all pending data.
pub trait VideoSink {
    type Error;
    fn poll(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn format(&mut self, generation: u64, pts: Duration, format: Format)
    -> Result<(), Self::Error>;
    fn present(&mut self, frame: &Frame) -> Result<Status, Self::Error>;
    fn set_paused(&mut self, paused: bool) -> Result<(), Self::Error>;
    fn reset(&mut self) -> Result<(), Self::Error>;
    fn stop(&mut self) -> Result<(), Self::Error>;
}

#[cfg(feature = "gstreamer")]
pub mod gstreamer;
#[cfg(feature = "mirroring")]
pub mod player;
pub mod video;
