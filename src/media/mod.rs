//! Headless audio for one stream. No RTP sockets, decoding or device output.
mod audio;
mod clock;
mod jitter;
mod rtp;

pub use audio::{Audio, AudioFrame, AudioSink, Config, InvalidConfig, NullSink, Stats};
pub use clock::{Clock, VirtualClock};
pub use jitter::DropReason;
pub use rtp::RtpPacket;
