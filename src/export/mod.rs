//! Explicit, session-scoped sinks for owned clear media. Never infer consent
//! from pairing. The caller ends the sink when authorization ends.
mod avc;
mod live;
pub use live::{Exports, Options, Tap};
mod dump;
mod files;
pub use dump::{Dump, DumpKind, Encoding};
mod mp4;
#[cfg(all(feature = "discovery", feature = "mirroring"))]
mod music;
#[cfg(all(feature = "artwork", feature = "discovery", feature = "mirroring"))]
pub use music::Presentation;
mod rtp;
mod sidecar;
pub use mp4::{Audio, Codec, Format, Recorder, Video};
pub use rtp::Forwarder;
pub use sidecar::{Cover, Current, Dacp, Snapshots, Track, TrackWriter};

/// An assertion by the trusted operator/session owner, never a wire field.
#[derive(Clone, Copy)]
pub enum Source {
    OwnedAudio(u64),
    OwnedMirror(u64),
    Unauthorized,
    DirectHls,
    Protected,
}
impl Source {
    fn generation(self) -> Result<u64, Error> {
        match self {
            Self::OwnedAudio(g) | Self::OwnedMirror(g) => Ok(g),
            _ => Err(Error::Excluded),
        }
    }
    fn check(self, g: u64) -> Result<(), Error> {
        if self.generation()? == g {
            Ok(())
        } else {
            Err(Error::Stale)
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Excluded,
    Stale,
    Invalid,
    Limit,
    Storage,
    Network,
    Cleanup,
    Stopped,
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}
impl From<nix::Error> for Error {
    fn from(_: nix::Error) -> Self {
        Self::Storage
    }
}
/// Cumulative per-output caps, including container overhead.
#[derive(Clone, Copy)]
pub struct Limits {
    pub bytes: u32,
    pub files: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 256 * 1024 * 1024,
            files: 32,
        }
    }
}
impl Limits {
    fn validate(self) -> Result<(), Error> {
        if self.bytes == 0 || !(1..=1024).contains(&self.files) {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    fn charge(&mut self, size: usize) -> Result<(), Error> {
        self.bytes = self
            .bytes
            .checked_sub(u32::try_from(size).map_err(|_| Error::Limit)?)
            .ok_or(Error::Limit)?;
        Ok(())
    }
}
const MAX_UNIT: usize = 1024 * 1024;
