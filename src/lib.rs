//! Receiver components and bounded RTSP control transport.
mod control;
mod transport;
pub mod wire;

pub use transport::serve;
#[cfg(feature = "discovery")]
pub mod discovery;
