//! Per-owner gain at the signed, little-endian 16-bit PCM boundary. No mixer I/O.

/// AirPlay's explicit mute, distinct from the bottom of the slider.
pub const MUTE: f64 = -144.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidLevel,
    InvalidCeiling,
    InvalidRange,
    PartialSample,
    InvalidParameter,
}

/// Immutable operator policy. Default: unity, no boost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    initial: f64,
    ceiling: f64,
    low: f64,
    high: f64,
    taper: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            initial: 0.0,
            ceiling: 0.0,
            low: -30.0,
            high: 0.0,
            taper: false,
        }
    }
}

impl Settings {
    /// Initial sender position in dB and maximum permitted gain in dB.
    pub fn new(initial: f64, ceiling: f64) -> Result<Self, Error> {
        validate(initial)?;
        if !ceiling.is_finite() || ceiling > 0.0 {
            return Err(Error::InvalidCeiling);
        }
        Ok(Self {
            initial,
            ceiling,
            ..Self::default()
        })
    }

    /// Map an initial slider fraction linearly to the sender's dB interval.
    pub fn from_fraction(fraction: f64, ceiling: f64) -> Result<Self, Error> {
        if !(0.0..=1.0).contains(&fraction) {
            return Err(Error::InvalidLevel);
        }
        let initial = if fraction == 0.0 {
            MUTE
        } else {
            30.0 * fraction - 30.0
        };
        Self::new(initial, ceiling)
    }

    /// Configure the range before limiting. A positive high endpoint is
    /// permitted, but actual output cannot exceed the nonpositive ceiling.
    pub fn with_curve(mut self, low: f64, high: f64, taper: bool) -> Result<Self, Error> {
        if !low.is_finite() || !high.is_finite() || low >= 0.0 || low >= high {
            return Err(Error::InvalidRange);
        }
        self.low = low;
        self.high = high;
        self.taper = taper;
        Ok(self)
    }

    fn effective(self, sender: f64) -> f64 {
        if sender <= -30.0 {
            return sender;
        }
        let fraction = (sender + 30.0) / 30.0;
        // Keep native readback exact for the default range. Interpolate
        // without subtracting endpoints, whose difference could overflow.
        let flat = if self.low == -30.0 && self.high == 0.0 {
            sender
        } else {
            self.low * (1.0 - fraction) + self.high * fraction
        };
        let db = if self.taper {
            flat.max(self.high + 10.0 * fraction.log2())
        } else {
            flat
        };
        db.min(self.ceiling)
    }
}

fn validate(db: f64) -> Result<(), Error> {
    if db == MUTE || (-30.0..=0.0).contains(&db) {
        Ok(())
    } else {
        Err(Error::InvalidLevel)
    }
}

/// One accepted position and its precomputed multiplier. Snapshot once per block.
#[derive(Clone, Copy, Debug)]
pub struct Gain {
    settings: Settings,
    sender: f64,
    effective: f64,
    scale: f64,
}

impl Gain {
    pub fn new(settings: Settings) -> Self {
        Self::at(settings, settings.initial)
    }

    fn at(settings: Settings, sender: f64) -> Self {
        let effective = settings.effective(sender);
        let scale = if sender <= -30.0 {
            0.0
        } else {
            10f64.powf(effective / 20.0)
        };
        Self {
            settings,
            sender,
            effective,
            scale,
        }
    }

    /// Accept -30 through 0 dB or [`MUTE`]. Invalid changes are atomic failures.
    pub fn set(&mut self, sender_db: f64) -> Result<(), Error> {
        validate(sender_db)?;
        *self = Self::at(self.settings, sender_db);
        Ok(())
    }

    pub fn sender_db(&self) -> f64 {
        self.sender
    }

    /// Applied dB for native readback. Silent sender positions retain their
    /// sentinel (-30 for the bottom of the slider or -144 for explicit mute).
    pub fn effective_db(&self) -> f64 {
        self.effective
    }

    /// Apply exactly one native volume parameter for a verified, live owner.
    /// A read returns the full text/parameters body. A write has no reply body.
    pub fn parameter(&mut self, write: bool, body: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        if body.len() > 1024 {
            return Err(Error::InvalidParameter);
        }
        let body = body.strip_suffix(b"\r\n").unwrap_or(body);
        if !write {
            if body != b"volume" {
                return Err(Error::InvalidParameter);
            }
            return Ok(Some(
                format!("volume: {:?}\r\n", self.effective_db()).into_bytes(),
            ));
        }
        let db = body
            .strip_prefix(b"volume:")
            .and_then(|value| str::from_utf8(value).ok())
            .map(|value| value.trim_matches([' ', '\t']))
            // Reject exponents and underflow-to-unity spellings, as well as
            // multiple lines. This parameter contains a single decimal.
            .filter(|value| {
                value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.'))
            })
            .and_then(|value| value.parse().ok())
            .ok_or(Error::InvalidParameter)?;
        self.set(db)?;
        Ok(None)
    }

    /// Scale a complete interleaved block in place, keeping sample count and timing.
    pub fn apply(&self, pcm: &mut [u8]) -> Result<(), Error> {
        let (samples, tail) = pcm.as_chunks_mut::<2>();
        if !tail.is_empty() {
            return Err(Error::PartialSample);
        }
        if self.scale == 0.0 {
            pcm.fill(0);
        } else if self.scale != 1.0 {
            for sample in samples {
                let value = f64::from(i16::from_le_bytes(*sample)) * self.scale;
                *sample = (value.round() as i16).to_le_bytes();
            }
        }
        Ok(())
    }
}

#[cfg(all(feature = "discovery", feature = "mirroring"))]
pub(crate) use native::{Control, Track, parameter};

#[cfg(all(feature = "discovery", feature = "mirroring"))]
mod native {
    use super::{Gain, Settings};
    use crate::control::native::{MediaType, Request, Response, Route, Status};
    use std::{
        io,
        sync::{Arc, Mutex, Weak},
    };

    /// Only a live decoder owns this. A new playback gets a fresh track even
    /// when the player reuses a device. No delayed command can outlive it.
    pub(crate) struct Track {
        settings: Settings,
        state: Arc<Mutex<Option<Gain>>>,
    }

    pub(crate) struct Control(Weak<Mutex<Option<Gain>>>);

    impl Track {
        pub fn new(settings: Settings) -> Self {
            Self {
                settings,
                state: Arc::default(),
            }
        }

        pub fn control(&self) -> Control {
            Control(Arc::downgrade(&self.state))
        }

        /// Called only after the audio sink opens successfully.
        pub fn enable(&self) {
            if let Ok(mut state) = self.state.lock() {
                *state = Some(Gain::new(self.settings));
            }
        }

        pub fn write(&self, output: &mut dyn io::Write, pcm: &mut [u8]) -> io::Result<()> {
            // Never hold the control lock across scaling or sink I/O.
            let gain = self
                .state
                .lock()
                .ok()
                .and_then(|state| *state)
                .ok_or(io::ErrorKind::BrokenPipe)?;
            gain.apply(pcm).map_err(|_| io::ErrorKind::InvalidData)?;
            output.write_all(pcm)
        }
    }

    impl Control {
        pub fn handle(&self, request: &Request) -> Response {
            let state = self.0.upgrade();
            let mut locked = state.as_ref().and_then(|state| state.lock().ok());
            parameter(request, locked.as_deref_mut().and_then(Option::as_mut))
        }
    }

    /// The owning session and grant must have been checked by the caller.
    pub(crate) fn parameter(request: &Request, gain: Option<&mut Gain>) -> Response {
        let Some(gain) = gain else {
            return Response::empty(Status::Unavailable);
        };
        match gain.parameter(request.route == Route::SetParameter, &request.body) {
            Ok(Some(body)) => Response::with_body(Status::Ok, MediaType::Parameters, body),
            Ok(None) => Response::empty(Status::Ok),
            Err(_) => Response::empty(Status::BadRequest),
        }
    }
}
