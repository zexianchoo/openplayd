//! Loopback RTSP control channel. No media or authentication support yet.
mod control;
mod transport;
pub mod wire;

pub use transport::serve;
