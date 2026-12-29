//! Plays videos that a paired sender names by URL.
mod decoder;
mod encrypted;
mod fetch;
mod hls;
mod player;
mod playlist;
mod relay;
mod session;
mod source;
mod target;
#[cfg(test)]
mod testing;

use crate::mirror::OpenOutput;
pub use hls::{Hls, HlsPlayer};
pub(crate) use session::{Session, Stage};
use std::ffi::OsString;
pub use target::Policy;

/// The size and rate that every video is converted to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Even, like `height`.
    pub width: u32,
    pub height: u32,
    /// Pictures per second.
    pub rate: u32,
}

impl Picture {
    /// Size of one yuv420p picture.
    pub(crate) fn bytes(self) -> usize {
        self.width as usize * self.height as usize * 3 / 2
    }
}

/// What the operator chose for playing videos.
pub struct Outputs {
    /// The `ffmpeg` program.
    pub decoder: OsString,
    pub picture: Picture,
    /// Gets one yuv420p picture per write, when it is due. `WouldBlock` means
    /// that it cannot take one yet. Any other error ends the video.
    pub video: OpenOutput,
    /// Gets s16le stereo at 44.1 kHz. Without it, videos play silently.
    pub sound: Option<OpenOutput>,
    pub policy: Policy,
    pub notice: Box<dyn Fn(Notice) + Send + Sync>,
}

/// Progress for the operator. Never names a video, address or sender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Loading,
    Ready,
    Buffering,
    Ended,
    Stopped,
    Failed(Reason),
}

/// Why a video could not play. Carries nothing from the sender or the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The address, redirect or link is not allowed.
    Denied = 1,
    /// The source did not answer, or refused.
    Unavailable,
    /// Live, not seekable, or a format this receiver does not play.
    Unsupported,
    Protected,
    TooLarge,
    /// Nothing new could be shown for too long.
    Stalled,
    Decoder,
    Output,
}

#[cfg(test)]
impl testing::Origin {
    fn target(&self, path: &str) -> target::Target {
        target::Target::parse(&self.url(path)).unwrap()
    }
}
