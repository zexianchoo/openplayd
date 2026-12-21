use std::time::Duration;

/// Already separated RTP fields for one stream, not an on-wire datagram.
pub struct RtpPacket<'a> {
    pub sequence: u16,
    pub timestamp: u32,
    pub payload: &'a [u8],
}

pub(super) struct Packet {
    pub sequence: u16,
    pub timestamp: u32,
    pub payload: Box<[u8]>,
    pub arrived: Duration,
}

impl RtpPacket<'_> {
    pub(super) fn into_owned(self, arrived: Duration) -> Packet {
        Packet {
            sequence: self.sequence,
            timestamp: self.timestamp,
            payload: self.payload.into(),
            arrived,
        }
    }
}
