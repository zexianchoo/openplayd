use super::{Format, Frame, Status, VideoSink};
use std::{convert::Infallible, time::Duration};

/// Headless video counters. Never retains pixels or an unbounded event log.
#[derive(Default)]
pub struct NullVideo {
    pub presented: u64,
    pub formats: u64,
    pub last_pts: Option<Duration>,
    pub stopped: bool,
}

impl VideoSink for NullVideo {
    type Error = Infallible;

    fn format(&mut self, _: u64, _: Duration, _: Format) -> Result<(), Infallible> {
        self.formats = self.formats.saturating_add(1);
        Ok(())
    }

    fn present(&mut self, frame: &Frame) -> Result<Status, Infallible> {
        self.presented = self.presented.saturating_add(1);
        self.last_pts = Some(frame.pts);
        Ok(Status::Accepted)
    }

    fn set_paused(&mut self, _: bool) -> Result<(), Infallible> {
        Ok(())
    }
    fn reset(&mut self) -> Result<(), Infallible> {
        self.last_pts = None;
        Ok(())
    }
    fn stop(&mut self) -> Result<(), Infallible> {
        self.stopped = true;
        Ok(())
    }
}
