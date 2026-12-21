//! Video-only sink boundary. No audio clock or device is started by the probe.
use crate::media::video::Format;
use std::time::Duration;

mod null;
pub use null::NullVideo;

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
