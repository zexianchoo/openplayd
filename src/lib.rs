//! Receiver components and bounded RTSP control transport.
mod control;
mod transport;
pub mod wire;

pub use transport::{Profile, receive, serve};
pub mod auth;
#[cfg(feature = "discovery")]
pub mod discovery;
pub mod media;
pub mod output;
pub mod playback;
pub mod session;
