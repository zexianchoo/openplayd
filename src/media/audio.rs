use super::{Clock, DropReason, RtpPacket, clock::Timeline, jitter::Jitter, rtp::Packet};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Config {
    /// RTP timestamp ticks per second.
    pub clock_rate: u32,
    /// Both queue capacity and maximum forward distance from the next sequence.
    pub max_packets: u16,
    /// Maximum queued payload bytes, also the limit for any one packet.
    pub max_bytes: usize,
    pub max_wait: Duration,
}

#[derive(Debug)]
pub struct InvalidConfig;

#[derive(Clone, Debug)]
pub struct AudioFrame {
    pub generation: u64,
    pub sequence: u16,
    pub timestamp: u32,
    pub playout: Duration,
    pub payload: Box<[u8]>,
}

/// Synchronous handoff of owned, undecoded audio. No scheduling or device I/O.
pub trait AudioSink {
    fn write(&mut self, frame: AudioFrame);
}

#[derive(Default)]
pub struct NullSink {
    pub packets: u64,
    pub bytes: u64,
}

impl AudioSink for NullSink {
    fn write(&mut self, frame: AudioFrame) {
        self.packets = self.packets.saturating_add(1);
        self.bytes = self.bytes.saturating_add(frame.payload.len() as u64);
    }
}

/// Cumulative across flushes. Timestamp errors are detected only after reordering.
#[derive(Default)]
pub struct Stats {
    pub lost: u64,
    pub late: u64,
    pub invalid_timestamps: u64,
}

pub struct Audio<'a, S> {
    clock: &'a dyn Clock,
    config: Config,
    queue: Jitter,
    timeline: Timeline,
    generation: u64,
    sink: S,
    stats: Stats,
}

impl<'a, S: AudioSink> Audio<'a, S> {
    /// All limits must be positive. Keep the window below half the sequence space.
    pub fn new(clock: &'a dyn Clock, sink: S, config: Config) -> Result<Self, InvalidConfig> {
        if config.clock_rate == 0
            || !(1..32768).contains(&config.max_packets)
            || config.max_bytes == 0
            || config.max_wait.is_zero()
        {
            return Err(InvalidConfig);
        }
        Ok(Self {
            clock,
            config,
            sink,
            generation: 0,
            queue: Jitter::default(),
            timeline: Timeline::default(),
            stats: Stats::default(),
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    /// Pending packet count and payload bytes.
    pub fn queued(&self) -> (usize, usize) {
        self.queue.queued()
    }

    /// Pass the generation captured at ingress, not at completion. Success
    /// means admitted, not necessarily delivered. Expiry wins ties with arrival.
    pub fn push(&mut self, generation: u64, packet: RtpPacket<'_>) -> Result<(), DropReason> {
        if generation != self.generation {
            return Err(DropReason::StaleGeneration);
        }
        let now = self.clock.now();
        self.expire(now);
        match self.queue.insert(packet, now, self.config) {
            Ok(Some(packet)) => {
                self.deliver(packet);
                self.drain(0);
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(reason) => {
                if reason == DropReason::Late {
                    self.stats.late = self.stats.late.saturating_add(1);
                }
                Err(reason)
            }
        }
    }

    /// Call on clock ticks even when no more packets arrive.
    pub fn poll(&mut self) {
        self.expire(self.clock.now());
    }

    fn expire(&mut self, now: Duration) {
        self.drain(self.queue.expired_prefix(now, self.config.max_wait));
    }

    fn drain(&mut self, mut expired: usize) {
        while let Some((packet, skipped)) = self.queue.pop_ready(expired > 0) {
            expired = expired.saturating_sub(1);
            self.stats.lost = self.stats.lost.saturating_add(u64::from(skipped));
            self.deliver(packet);
        }
    }

    fn deliver(&mut self, packet: Packet) {
        let Some(playout) =
            self.timeline
                .playout(packet.timestamp, packet.arrived, self.config.clock_rate)
        else {
            self.stats.invalid_timestamps = self.stats.invalid_timestamps.saturating_add(1);
            return;
        };
        self.sink.write(AudioFrame {
            generation: self.generation,
            sequence: packet.sequence,
            timestamp: packet.timestamp,
            playout,
            payload: packet.payload,
        });
    }

    /// End of input: missing predecessors cannot arrive after this point.
    pub(crate) fn finish(&mut self) {
        self.drain(self.queue.queued().0);
    }

    /// Discard rather than drain, including when a deadline has elapsed.
    pub fn flush(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.queue = Jitter::default();
        self.timeline = Timeline::default();
    }

    /// As `flush`, but the sender has already named the first sequence.
    /// It can now arrive out of order, or be counted as lost at deadline.
    pub fn flush_from(&mut self, sequence: u16) {
        self.flush();
        self.queue.expect(sequence);
    }
}
