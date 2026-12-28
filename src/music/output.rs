use crate::{
    output::player::{Player, Window},
    session::SessionId,
};
use std::{
    ffi::OsString,
    io,
    sync::Arc,
    time::{Duration, Instant},
};

/// Receives the registry allocation identity and exact, exclusive grant expiry.
pub type OpenSink = Box<dyn Fn(&SessionId, Instant) -> io::Result<Box<dyn Sink>> + Send + Sync>;

/// Operator choice. Both closures must target the same sink. Check validates
/// the profile without starting playback. Open is called only for a verified
/// owner with a supported stream. Neither may block the control thread.
pub struct Output {
    pub check: Box<dyn Fn() -> io::Result<()> + Send + Sync>,
    pub open: OpenSink,
}

impl Output {
    /// Sound-only child on the selected output. No video process. A missing
    /// name selects the default only when expressly requested by the caller.
    pub fn player(program: &Player, device: Option<OsString>) -> Self {
        let player = Arc::new(program.for_sound(device));
        let check = player.clone();
        Self {
            check: Box::new(move || check.check_sound()),
            open: Box::new(move |_, _| {
                Ok(Box::new(Speaker {
                    player: player.clone(),
                    current: Some(player.open()?),
                }))
            }),
        }
    }
}

struct Speaker {
    player: Arc<Player>,
    current: Option<Window>,
}

impl Sink for Speaker {
    fn write(&mut self, frame: Pcm<'_>) -> io::Result<()> {
        let window = match &mut self.current {
            Some(window) => window,
            slot => slot.insert(self.player.open()?),
        };
        window.write_lossless(frame.samples)
    }

    fn reset(&mut self, _: u64) -> io::Result<()> {
        // Write::flush checks liveness but cannot retract queued PCM. Stop
        // that process and reopen only on the next generation's first frame.
        self.current = None;
        Ok(())
    }
}

/// A due packet before decoding, for explicit local consumers. Authenticated
/// sender data is still untrusted and may fail to decode.
pub struct Encoded<'a> {
    pub generation: u64,
    pub sequence: u16,
    pub timestamp: u32,
    pub cookie: [u8; 24],
    pub duration_samples: u32,
    pub bytes: &'a [u8],
}

/// A due block, after gain. Samples are interleaved L/R s16le at 44100 Hz.
pub struct Pcm<'a> {
    pub generation: u64,
    pub sequence: u16,
    /// Sender RTP ticks, wrapping at 2^32.
    pub timestamp: u32,
    /// Deadline on the stream's monotonic clock, excluding pauses.
    pub playout: Duration,
    /// Missing packets declared by the reorder buffer since stream setup.
    pub lost: u64,
    pub samples: &'a [u8],
}

/// A parameter of this sink's authorized connection, never another session.
pub struct Parameter<'a> {
    /// Validated RTSP CSeq for this update.
    pub order: u64,
    pub write: bool,
    pub content_type: Option<&'a str>,
    pub rtp_info: Option<&'a str>,
    pub body: &'a [u8],
}

pub enum Reply {
    Unsupported,
    Invalid,
    Unavailable,
    Applied,
    /// A text/parameters body of at most 1024 bytes.
    Value(Vec<u8>),
}

/// One stream. Callbacks run serially on the authorized control thread, with
/// no receiver locks held. Use bounded nonblocking handoff only: return an
/// error on backpressure. Drop must stop output and discard queued samples.
pub trait Sink {
    fn write(&mut self, frame: Pcm<'_>) -> io::Result<()>;

    /// Optional ordered pre-decode tap. There is no recording by default.
    fn encoded(&mut self, _unit: Encoded<'_>) {}

    /// Discard any buffered output before acknowledging a successful FLUSH.
    fn reset(&mut self, _generation: u64) -> io::Result<()> {
        Ok(())
    }

    /// Optional track controls. Never acknowledge an unapplied change.
    fn parameter(&mut self, _request: Parameter<'_>) -> Reply {
        Reply::Unsupported
    }
}

#[cfg(feature = "artwork")]
mod artwork {
    use super::*;
    use crate::output::now_playing::{NowPlaying, Sink as Display};

    impl Output {
        /// Attach a session-local optional display. Failure to create a display
        /// does not interrupt music or acknowledge any artwork request.
        pub fn with_artwork<D: Display + 'static>(
            self,
            display: impl Fn() -> io::Result<D> + Send + Sync + 'static,
        ) -> Self {
            let Self { check, open } = self;
            Self {
                check,
                open: Box::new(move |owner, expires| {
                    let audio = open(owner, expires)?;
                    let Ok(display) =
                        display().and_then(|sink| NowPlaying::new(owner, expires, sink))
                    else {
                        return Ok(audio);
                    };
                    Ok(Box::new(Decorated {
                        display,
                        owner: owner.clone(),
                        audio,
                    }))
                }),
            }
        }
    }

    struct Decorated {
        display: NowPlaying,
        owner: SessionId,
        audio: Box<dyn Sink>,
    }
    impl Sink for Decorated {
        fn write(&mut self, frame: Pcm<'_>) -> io::Result<()> {
            self.audio.write(frame)
        }
        fn encoded(&mut self, unit: Encoded<'_>) {
            self.audio.encoded(unit);
        }
        fn reset(&mut self, generation: u64) -> io::Result<()> {
            self.display.reset();
            self.audio.reset(generation)
        }
        fn parameter(&mut self, p: Parameter<'_>) -> Reply {
            if p.write
                && let Some(mime) = p.content_type
                && [
                    "application/x-dmap-tagged",
                    "image/none",
                    "image/png",
                    "image/jpeg",
                ]
                .iter()
                .any(|allowed| mime.eq_ignore_ascii_case(allowed))
            {
                if self
                    .display
                    .parameter(&self.owner, mime, p.rtp_info, p.order, p.body)
                {
                    Reply::Applied
                } else {
                    Reply::Invalid
                }
            } else {
                self.audio.parameter(p)
            }
        }
    }
}
