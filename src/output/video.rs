//! Route-local targets. These are requests, never measurements of the sender or screen.
mod filters;
pub mod renderer;
pub mod stats;
pub use filters::{Rotation, Transform};
use renderer::{Color, Decoder, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Mirror,
    Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Dimensions,
    Rate,
    Memory,
    Display,
    Route,
    Delay,
    Decoder,
}

/// Bounds verified by the host for the selected H.264 decode and display path.
/// `frame_bytes` is the space available for one packed YUV420 picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub width: u32,
    pub height: u32,
    /// Refresh ceiling for this geometry. For strict high-refresh selection
    /// this must be the exact supported rate, not just an upper bound.
    pub refresh_hz: u16,
    pub max_fps: u16,
    pub frame_bytes: usize,
    /// The particular already-selected display. None means the default.
    pub display: Option<u16>,
    pub fullscreen: bool,
}

impl Capabilities {
    /// Conservative software target, not a hardware probe or a mode change.
    pub const PLAYER: Self = Self {
        width: 1920,
        height: 1080,
        refresh_hz: 60,
        max_fps: 30,
        frame_bytes: 1920 * 1080 * 3 / 2,
        display: None,
        fullscreen: true,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub width: u32,
    pub height: u32,
    /// Display preference, not a request for this many video frames per second.
    pub refresh_hz: u16,
    pub fps: u16,
    pub overscan: bool,
    pub display: Option<u16>,
    pub fullscreen: bool,
    pub sender_reports: bool,
    pub transform: Transform,
    pub decoder: Decoder,
    pub color: Color,
    /// Direct PCM offset. Mirror sync is a separate routing policy.
    pub delay_ms: i16,
}

/// Only validated profiles can enter the receiver. No HEVC path is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    route: Route,
    target: Request,
    selected_hz: u16,
}

/// Per-output display status. No field is a video frame rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refresh {
    pub configured_hz: u16,
    /// None after loss of the selected display or its capabilities.
    pub selected_hz: Option<u16>,
    /// Only a current observation from the selected backend can set this.
    pub confirmed_hz: Option<u16>,
}

impl Profile {
    pub const MIRROR: Self = Self {
        route: Route::Mirror,
        selected_hz: 60,
        target: Request {
            width: 1920,
            height: 1080,
            refresh_hz: 60,
            fps: 30,
            overscan: false,
            display: None,
            fullscreen: false,
            sender_reports: false,
            transform: Transform {
                horizontal: false,
                vertical: false,
                rotation: Rotation::None,
                crop: false,
            },
            delay_ms: 0,
            decoder: Decoder::Automatic,
            color: Color {
                bt709: false,
                rgb: Rgb::Default,
            },
        },
    };
    pub const DIRECT: Self = Self {
        route: Route::Direct,
        selected_hz: 60,
        target: Request {
            width: 1280,
            height: 720,
            ..Self::MIRROR.target
        },
    };

    #[cfg(all(feature = "mirroring", feature = "discovery"))]
    pub(crate) fn routed(mut self, video: super::routing::Video) -> Self {
        if video == super::routing::Video::Suppressed {
            self.target.fps = 1;
        }
        self
    }
    pub fn route(self) -> Route {
        self.route
    }
    /// Configured preference, including the original refresh before fallback.
    pub fn target(self) -> Request {
        self.target
    }

    /// Resolved display target for negotiation, not a measurement.
    pub fn selected_hz(self) -> u16 {
        self.selected_hz
    }

    /// Initial status. A profile cannot confirm the active display mode.
    pub fn refresh(self) -> Refresh {
        Refresh {
            configured_hz: self.target.refresh_hz,
            selected_hz: Some(self.selected_hz),
            confirmed_hz: None,
        }
    }

    #[cfg(feature = "direct")]
    pub fn picture(self) -> Result<crate::direct::Picture, Error> {
        if self.route != Route::Direct {
            return Err(Error::Route);
        }
        Ok(crate::direct::Picture {
            width: self.target.width,
            height: self.target.height,
            rate: self.target.fps.into(),
        })
    }
}

impl Request {
    /// The built-in player has no display probe. Preserve ordinary targets
    /// and use only its conservative software tier for high-refresh fallback.
    pub fn resolve_player(self, route: Route) -> Result<Profile, Error> {
        let caps = Capabilities::PLAYER;
        if self.refresh_hz <= caps.refresh_hz {
            self.resolve(route, caps)
        } else {
            self.resolve_display(route, caps, &[caps.refresh_hz])
        }
    }

    /// Strict selection. Above 60 Hz require an exact capability, never infer
    /// intermediate modes from the highest rate. See [`Self::resolve_display`].
    pub fn resolve(self, route: Route, caps: Capabilities) -> Result<Profile, Error> {
        if self.refresh_hz > 60 && self.refresh_hz != caps.refresh_hz {
            return Err(Error::Display);
        }
        self.checked(route, caps, self.refresh_hz)
    }

    /// Resolve against rates supplied by a trusted backend for this display
    /// at the requested size. Only the named high-refresh tiers allow fallback.
    /// An empty list is unavailable, never permission to use a different screen.
    pub fn resolve_display(
        self,
        route: Route,
        caps: Capabilities,
        supported_hz: &[u16],
    ) -> Result<Profile, Error> {
        if !(1..=255).contains(&self.refresh_hz) {
            return Err(Error::Rate);
        }
        if supported_hz.len() > 255
            || supported_hz
                .iter()
                .any(|&hz| hz == 0 || hz > 255 || hz > caps.refresh_hz)
        {
            return Err(Error::Display);
        }
        let selected = if supported_hz.contains(&self.refresh_hz) {
            self.refresh_hz
        } else if matches!(self.refresh_hz, 120 | 144 | 240) {
            [144, 120, 60]
                .into_iter()
                .find(|hz| *hz < self.refresh_hz && supported_hz.contains(hz))
                .ok_or(Error::Display)?
        } else {
            return Err(Error::Display);
        };
        self.checked(route, caps, selected)
    }

    fn checked(self, route: Route, caps: Capabilities, selected_hz: u16) -> Result<Profile, Error> {
        // Built-in paths cannot verify hardware. A host registry can open
        // explicit hardware through Factories, never via a silent fallback.
        if matches!(self.decoder, Decoder::V4l2 | Decoder::VideoToolbox) {
            return Err(Error::Decoder);
        }
        if !(-500..=500).contains(&self.delay_ms) {
            return Err(Error::Delay);
        }
        if self.display != caps.display || (self.fullscreen && !caps.fullscreen) {
            return Err(Error::Display);
        }
        if ((self.overscan || self.sender_reports) && route != Route::Mirror)
            || (self.delay_ms != 0 && route != Route::Direct)
        {
            return Err(Error::Route);
        }
        let (w, h) = (self.width, self.height);
        if w < 2
            || h < 2
            || !w.is_multiple_of(2)
            || !h.is_multiple_of(2)
            || w.max(h) > 1920
            || w.min(h) > 1080
        {
            return Err(Error::Dimensions);
        }
        if w > caps.width || h > caps.height || selected_hz > caps.refresh_hz {
            return Err(Error::Display);
        }
        if self.refresh_hz > 255
            || self.fps == 0
            // One frame of direct PCM plus the 35 ms lead must fit the
            // 64 KiB sound queue even when the decoder is running ahead.
            || (route == Route::Direct && self.fps < 4)
            || self.fps > selected_hz
            || self.fps > 60
            || self.fps > caps.max_fps
        {
            return Err(Error::Rate);
        }
        if (w * h * 3 / 2) as usize > caps.frame_bytes {
            return Err(Error::Memory);
        }
        Ok(Profile {
            route,
            target: self,
            selected_hz,
        })
    }
}
