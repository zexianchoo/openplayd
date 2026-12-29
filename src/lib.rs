//! Receiver components and bounded RTSP control transport.
mod control;
mod transport;
pub mod wire;

pub use transport::{Profile, receive, serve};
pub mod access;
pub mod auth;
#[cfg(feature = "direct")]
pub mod direct;
#[cfg(feature = "discovery")]
pub mod discovery;
#[cfg(unix)]
pub mod export;
pub mod media;
#[cfg(all(feature = "discovery", feature = "mirroring"))]
pub mod mirror;
#[cfg(all(feature = "discovery", feature = "mirroring"))]
pub mod music;
#[cfg(all(feature = "discovery", feature = "pairing"))]
pub mod native;
pub mod output;
pub mod playback;
pub mod receiver;
pub mod session;
pub mod telemetry;
