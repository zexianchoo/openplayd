//! Receiver components and bounded RTSP control transport.
mod control;
mod transport;
pub mod wire;

pub use transport::{Profile, receive, serve};
pub mod auth;
#[cfg(feature = "discovery")]
pub mod discovery;
pub mod media;
#[cfg(all(feature = "discovery", feature = "pairing"))]
pub mod native;
pub mod output;
pub mod playback;
#[cfg(all(feature = "discovery", feature = "pairing"))]
pub mod probe;
pub mod session;
