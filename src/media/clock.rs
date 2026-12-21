use std::{cell::Cell, time::Duration};

/// Monotonic elapsed time in a single clock domain.
pub trait Clock {
    fn now(&self) -> Duration;
}

#[derive(Default)]
pub struct VirtualClock(Cell<Duration>);

impl VirtualClock {
    pub fn advance(&self, by: Duration) {
        self.0.set(self.now().saturating_add(by));
    }
}

impl Clock for VirtualClock {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

#[derive(Default)]
pub(super) struct Timeline {
    last: Option<(u32, Duration)>,
    remainder: u64,
}

impl Timeline {
    /// Convert only in sequence order. Anchor the first sample to receiver time,
    /// then use sender ticks, carrying fractional nanoseconds between packets.
    pub fn playout(&mut self, timestamp: u32, now: Duration, rate: u32) -> Option<Duration> {
        let Some((previous, time)) = self.last else {
            self.last = Some((timestamp, now));
            return Some(now);
        };
        let ticks = timestamp.wrapping_sub(previous);
        if ticks >= 1 << 31 {
            return None; // Backward or ambiguous. Don't move the anchor.
        }
        let scaled = u64::from(ticks) * 1_000_000_000 + self.remainder;
        let rate = u64::from(rate);
        let next = time.checked_add(Duration::from_nanos(scaled / rate))?;
        self.remainder = scaled % rate;
        self.last = Some((timestamp, next));
        Some(next)
    }
}
