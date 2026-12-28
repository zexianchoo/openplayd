//! Audio and picture selection. Reported latency is not a playout offset.
use std::{ffi::OsString, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Latency,
    Offset,
}

/// A validated signed millisecond offset. Positive means later sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offset(i16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    Off,
    Enabled(Offset),
}

impl Sync {
    pub const ON: Self = Self::Enabled(Offset(0));

    pub fn offset(ms: i16) -> Result<Self, Error> {
        if !(-999..=999).contains(&ms) {
            return Err(Error::Offset);
        }
        Ok(Self::Enabled(Offset(ms)))
    }

    pub fn milliseconds(self) -> Option<i16> {
        match self {
            Self::Off => None,
            Self::Enabled(Offset(ms)) => Some(ms),
        }
    }

    /// Shift the original timestamp once, never a previous adjusted deadline.
    /// None means deliver without waiting for a timestamp.
    pub fn deadline(self, timestamp: Duration) -> Option<Duration> {
        let ms = self.milliseconds()?;
        let delta = Duration::from_millis(u64::from(ms.unsigned_abs()));
        Some(if ms < 0 {
            timestamp.saturating_sub(delta)
        } else {
            timestamp.saturating_add(delta)
        })
    }
}

impl std::str::FromStr for Sync {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Error> {
        match s {
            "no" => Ok(Self::Off),
            "yes" => Ok(Self::ON),
            _ => Self::offset(s.parse().map_err(|_| Error::Offset)?),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Video {
    #[default]
    Display,
    /// Consume the full stream headlessly, including picture timing.
    Null,
    /// No presentation or picture clock. Request at most one mirror fps.
    Suppressed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    Off,
    Default,
    Device(OsString),
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routing {
    pub video: Video,
    pub music: Sync,
    pub mirror: Sync,
    latency_micros: u32,
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            video: Video::Display,
            music: Sync::Off,
            mirror: Sync::ON,
            latency_micros: 250_000,
        }
    }
}

impl Routing {
    pub fn with_latency(mut self, seconds: f64) -> Result<Self, Error> {
        if !(0.0..=10.0).contains(&seconds) {
            return Err(Error::Latency);
        }
        self.latency_micros = (seconds * 1_000_000.0).round() as u32;
        Ok(self)
    }

    pub fn latency_micros(self) -> u32 {
        self.latency_micros
    }

    pub fn mirror_clock(self) -> Sync {
        if self.video == Video::Suppressed {
            Sync::Off
        } else {
            self.mirror
        }
    }
}

#[cfg(all(feature = "discovery", feature = "mirroring"))]
mod native {
    use super::{Sound, Video};
    use crate::mirror::{OpenOutput, Output};
    use std::{ffi::OsStr, io};

    fn null() -> OpenOutput {
        Box::new(|| Ok(Box::new(io::sink())))
    }

    impl Video {
        /// Never start a display for either headless mode. Drain the stream
        /// internally so suppression does not back up either decoder.
        pub fn open(self, display: &OpenOutput) -> io::Result<Output> {
            match self {
                Self::Display => display(),
                Self::Null | Self::Suppressed => Ok(Box::new(io::sink())),
            }
        }
    }

    impl Sound {
        /// Check exactly the requested device via the trusted backend before
        /// advertising. A failed check is final, never a fallback to default.
        pub fn select(
            &self,
            checked: impl FnOnce(Option<&OsStr>) -> io::Result<OpenOutput>,
        ) -> io::Result<Option<OpenOutput>> {
            match self {
                Self::Off => Ok(None),
                Self::Null => Ok(Some(null())),
                Self::Default => checked(None).map(Some),
                Self::Device(name) if name.is_empty() => Err(io::ErrorKind::InvalidInput.into()),
                Self::Device(name) => checked(Some(name)).map(Some),
            }
        }
    }
}
