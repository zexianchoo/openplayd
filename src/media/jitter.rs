use super::{Config, RtpPacket, rtp::Packet};
use std::{collections::VecDeque, time::Duration};

#[derive(Debug, PartialEq, Eq)]
pub enum DropReason {
    StaleGeneration,
    EmptyPayload,
    ByteLimit,
    OutsideWindow,
    Duplicate,
    Late,
}

#[derive(Default)]
pub(super) struct Jitter {
    expected: Option<u16>,
    // Ordered by forward distance from expected, not raw sequence number.
    pending: VecDeque<Packet>,
    bytes: usize,
}

impl Jitter {
    pub fn expect(&mut self, sequence: u16) {
        self.expected = Some(sequence);
    }

    pub fn queued(&self) -> (usize, usize) {
        (self.pending.len(), self.bytes)
    }

    /// Return the next in-order packet directly, even if the queue is full.
    pub fn insert(
        &mut self,
        packet: RtpPacket<'_>,
        now: Duration,
        config: Config,
    ) -> Result<Option<Packet>, DropReason> {
        let len = packet.payload.len();
        if len == 0 {
            return Err(DropReason::EmptyPayload);
        }
        if len > config.max_bytes {
            return Err(DropReason::ByteLimit);
        }
        let expected = self.expected.unwrap_or(packet.sequence);
        let distance = packet.sequence.wrapping_sub(expected);
        if distance == 0 {
            self.expected = Some(expected.wrapping_add(1));
            return Ok(Some(packet.into_owned(now)));
        }
        if distance >= 1 << 15 {
            return Err(DropReason::Late);
        }
        // At most one packet for each distance in 1..=max_packets.
        if distance > config.max_packets {
            return Err(DropReason::OutsideWindow);
        }
        let index = match self
            .pending
            .binary_search_by_key(&distance, |p| p.sequence.wrapping_sub(expected))
        {
            Ok(_) => return Err(DropReason::Duplicate),
            Err(index) => index,
        };
        if len > config.max_bytes - self.bytes {
            return Err(DropReason::ByteLimit);
        }
        self.pending.insert(index, packet.into_owned(now));
        self.bytes += len;
        Ok(None)
    }

    /// Release through the furthest expired packet. A later arrival closer to
    /// the gap cannot extend an older packet's deadline.
    pub fn expired_prefix(&self, now: Duration, wait: Duration) -> usize {
        self.pending
            .iter()
            .rposition(|p| now.saturating_sub(p.arrived) >= wait)
            .map_or(0, |index| index + 1)
    }

    pub fn pop_ready(&mut self, allow_gap: bool) -> Option<(Packet, u16)> {
        let skipped = self.pending.front()?.sequence.wrapping_sub(self.expected?);
        if skipped != 0 && !allow_gap {
            return None;
        }
        let packet = self.pending.pop_front()?;
        self.bytes -= packet.payload.len();
        self.expected = Some(packet.sequence.wrapping_add(1));
        Some((packet, skipped))
    }
}
