//! Lines mirrored sound up with the picture.
//!
//! Each video frame carries the sender's clock, and sync packets on the sound
//! control port say which sample belongs to which sender time. Video is shown as
//! it arrives, so sound waits until its sender time has reached the screen too.
//! Without a believable match, sound plays at once, as it does without video.
//! The delay inside the players and the speakers is not included.
use crate::{media::eld, output::routing::Sync};
use cidermill_airplay::audio::rtp::SyncPacket;
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Longest wait. A Mac sends sound well under this ahead of the picture, so a
/// larger difference means that the two clocks do not match.
pub const HOLD_LIMIT: Duration = Duration::from_millis(500);
/// Sound overdue by more than this is not believable either. A network stall can
/// make it later than `HOLD_LIMIT`.
const LATE_LIMIT: Duration = Duration::from_secs(5);
/// The quickest frame of the last one or two of these sets the picture's delay.
/// Forgetting older ones follows clocks that drift apart.
const WINDOW: Duration = Duration::from_secs(10);
/// 1900 to 1970. Senders may count sound from one and video from the other.
const EPOCHS: i64 = 2_208_988_800 * NANOS;
const NANOS: i64 = 1_000_000_000;

/// When sender times reach the screen. Shared by one session's video and sound.
#[derive(Clone)]
pub struct Picture {
    clock: Sync,
    pub(super) metrics: Option<crate::telemetry::Metrics>,
    #[cfg(unix)]
    pub export: Option<(u64, Arc<crate::export::Tap>)>,
    start: Instant,
    delays: Arc<Mutex<Delays>>,
}

/// Local minus sender time in nanoseconds, smallest per window.
#[derive(Default)]
struct Delays {
    /// Sender time of the last frame.
    last: i64,
    since: Option<Instant>,
    older: Option<i64>,
    newer: Option<i64>,
}

impl Picture {
    pub fn new() -> Self {
        Self {
            clock: Sync::ON,
            metrics: None,
            #[cfg(unix)]
            export: None,
            start: Instant::now(),
            delays: Arc::default(),
        }
    }

    pub fn with_clock(mut self, clock: Sync) -> Self {
        self.clock = clock;
        self
    }

    #[cfg(unix)]
    pub fn attach(&mut self, plan: &crate::export::Exports) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let g = NEXT.fetch_add(1, Ordering::Relaxed);
        self.export = plan
            .start(crate::export::Source::OwnedMirror(g))
            .ok()
            .map(|tap| (g, Arc::new(tap)));
    }

    /// Notes that the frame with this header timestamp was shown at `at`.
    pub fn shown(&self, timestamp: u64, at: Instant) {
        let sender = nanos(timestamp);
        let delay = self.local(at).saturating_sub(sender);
        let mut delays = self.delays.lock().unwrap_or_else(PoisonError::into_inner);
        // Frames arrive in order, so the clock restarted, or the last time was wrong.
        if delays.last.saturating_sub(sender) > HOLD_LIMIT.as_nanos() as i64 {
            *delays = Delays::default();
        }
        delays.last = sender;
        if delays.since.is_none_or(|since| at - since >= WINDOW) {
            delays.since = Some(at);
            delays.older = delays.newer.take();
        }
        delays.newer = Some(delays.newer.map_or(delay, |least| least.min(delay)));
    }

    /// Nanoseconds until sound from `sender` time is due, negative once it is
    /// overdue. `None` before the first picture.
    fn due_in(&self, sender: i64, now: Instant) -> Option<i64> {
        let delay = {
            let delays = self.delays.lock().unwrap_or_else(PoisonError::into_inner);
            delays.older.into_iter().chain(delays.newer).min()?
        };
        let due = sender.saturating_add(delay).saturating_sub(self.local(now));
        [0, EPOCHS, -EPOCHS]
            .into_iter()
            .map(|shift| due.saturating_add(shift))
            .min_by_key(|due| due.unsigned_abs())
    }

    fn local(&self, at: Instant) -> i64 {
        i64::try_from(at.saturating_duration_since(self.start).as_nanos()).unwrap_or(i64::MAX)
    }
}

/// Nanoseconds from seconds with a 32-bit fraction. The largest fits in `i64`.
fn nanos(timestamp: u64) -> i64 {
    ((u128::from(timestamp) * NANOS as u128) >> 32) as i64
}

/// Which sample belongs to which sender time.
#[derive(Clone, Copy)]
struct Anchor {
    sample: u32,
    sender: i64,
}

/// Decides when each sound frame plays.
pub struct Lineup {
    picture: Picture,
    anchor: Option<Anchor>,
}

impl Lineup {
    pub(super) fn metrics(&self) -> Option<&crate::telemetry::Metrics> {
        self.picture.metrics.as_ref()
    }

    pub fn new(picture: Picture) -> Self {
        Self {
            picture,
            anchor: None,
        }
    }

    #[cfg(unix)]
    pub fn export(&self) -> Option<&(u64, Arc<crate::export::Tap>)> {
        self.picture.export.as_ref()
    }

    /// Reads a control packet, and returns whether it was a sync packet. These
    /// are not encrypted, so a forged one can shift sound by up to `HOLD_LIMIT`.
    pub fn sync(&mut self, packet: &[u8]) -> bool {
        let Ok(sync) = SyncPacket::parse(packet) else {
            return false;
        };
        // As in UxPlay, the earlier of the two samples is the one due now.
        self.anchor = Some(Anchor {
            sample: sync.now_without_latency.get(),
            sender: nanos(sync.ntp.to_bits()),
        });
        true
    }

    /// Additional queue time from the trusted operator, not the sender.
    pub fn extra_hold(&self) -> Duration {
        let ms = self.picture.clock.milliseconds().unwrap_or(0).max(0);
        Duration::from_millis(ms as u64)
    }

    /// Whether the frame that starts at `sample` still has to wait.
    pub fn is_early(&self, sample: u32, now: Instant) -> bool {
        self.due_in(sample, now).is_some_and(|due| {
            due > 0 && Duration::from_nanos(due.unsigned_abs()) <= HOLD_LIMIT + self.extra_hold()
        })
    }

    /// Whether the frame that starts at `sample` is overdue by more than `limit`.
    pub fn is_late(&self, sample: u32, limit: Duration, now: Instant) -> bool {
        self.due_in(sample, now).is_some_and(|due| {
            let late = Duration::from_nanos(due.unsigned_abs());
            due < 0 && late > limit && late <= LATE_LIMIT
        })
    }

    fn due_in(&self, sample: u32, now: Instant) -> Option<i64> {
        let adjustment = i64::from(self.picture.clock.milliseconds()?) * 1_000_000;
        let anchor = self.anchor?;
        // Samples wrap around, so this is the shorter way between the two.
        let samples = sample.wrapping_sub(anchor.sample).cast_signed();
        let offset = i64::from(samples) * NANOS / i64::from(eld::RATE);
        self.picture
            .due_in(anchor.sender.saturating_add(offset), now)
            .map(|due| due.saturating_add(adjustment))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cidermill_airplay::time::{NtpTimestamp, RtpTimestamp};

    const MS: Duration = Duration::from_millis(1);

    /// A sender time in milliseconds as it is written in packets.
    fn stamp(ms: u64) -> u64 {
        (ms << 32) / 1000
    }

    fn sync(sample: u32, ntp: u64) -> [u8; 20] {
        let at = RtpTimestamp::new(sample);
        SyncPacket::new(
            true,
            at,
            NtpTimestamp::from_bits(ntp),
            at.wrapping_add(7497),
        )
        .encode()
    }

    /// A picture that takes `delay` to arrive, and a sync at sender second 100.
    fn lineup(delay: Duration, sample: u32, ntp: u64) -> (Lineup, Picture, Instant) {
        let picture = Picture::new();
        let start = picture.start;
        picture.shown(stamp(100_000), start + delay);
        let mut lineup = Lineup::new(picture.clone());
        assert!(lineup.sync(&sync(sample, ntp)));
        (lineup, picture, start)
    }

    #[test]
    fn configured_offsets_shift_the_matching_picture_once() {
        use crate::output::routing::Sync;
        for ms in [-999i16, -20, 0, 40, 999] {
            let (mut lineup, _, start) = lineup(2000 * MS, 0, stamp(100_000));
            lineup.picture.clock = Sync::offset(ms).unwrap();
            let due = start + Duration::from_millis((2000 + ms) as u64);
            assert!(lineup.is_early(0, due - MS));
            assert!(!lineup.is_early(0, due + MS));
            if ms > 0 {
                assert!(lineup.is_early(0, start + 1800 * MS));
            }
            lineup.picture.clock = Sync::Off;
            assert!(!lineup.is_early(0, due - MS));
            assert!(!lineup.is_late(0, MS, due + 100 * MS));
        }
    }

    #[test]
    fn sound_waits_for_the_picture_from_the_same_moment() {
        for sample in [0, 1_000_000, u32::MAX - 100] {
            let (lineup, _, start) = lineup(30 * MS, sample, stamp(100_000));
            // 100 ms of sound after the synced sample.
            let later = sample.wrapping_add(4410);
            for (sample, due) in [(sample, 30 * MS), (later, 130 * MS)] {
                assert!(lineup.is_early(sample, start + due - MS));
                assert!(!lineup.is_early(sample, start + due + MS));
            }
        }
    }

    #[test]
    fn either_clock_may_count_from_1900() {
        let epochs = 2_208_988_800_u64 << 32;
        let (lineup, _, start) = lineup(30 * MS, 0, stamp(100_000) + epochs);
        assert!(lineup.is_early(0, start + 29 * MS));
        assert!(!lineup.is_early(0, start + 31 * MS));

        let picture = Picture::new();
        let start = picture.start;
        picture.shown(stamp(100_000) + epochs, start + 30 * MS);
        let mut lineup = Lineup::new(picture);
        assert!(lineup.sync(&sync(0, stamp(100_000))));
        assert!(lineup.is_early(0, start + 29 * MS));
        assert!(!lineup.is_early(0, start + 31 * MS));
    }

    #[test]
    fn sound_never_waits_without_a_believable_match() {
        let picture = Picture::new();
        let now = picture.start;
        let mut lineup = Lineup::new(picture.clone());
        assert!(!lineup.is_early(0, now), "nothing known");
        assert!(lineup.sync(&sync(0, stamp(100_000))));
        assert!(!lineup.is_early(0, now), "no picture");
        picture.shown(stamp(99_000), now);
        assert!(!lineup.is_early(0, now), "a second ahead");
        picture.shown(stamp(500_000), now);
        assert!(!lineup.is_early(0, now), "long past");
        for ntp in [0, u64::MAX] {
            picture.shown(ntp, now);
            assert!(lineup.sync(&sync(u32::MAX, u64::MAX - ntp)));
            assert!(!lineup.is_early(0, now), "extremes");
        }
        assert!(!lineup.sync(&[0x80, 0xd6, 0, 0]));
        assert!(!lineup.sync(&[]));
    }

    #[test]
    fn the_quickest_recent_frame_sets_the_delay() {
        let (lineup, picture, start) = lineup(30 * MS, 0, stamp(100_000));
        // A frame held up on the network does not move the sound.
        picture.shown(stamp(100_100), start + 330 * MS);
        assert!(!lineup.is_early(0, start + 31 * MS));
        // But if every frame takes longer from now on, sound follows.
        for second in 1..=25 {
            let at = start + Duration::from_secs(second) + 80 * MS;
            picture.shown(stamp(100_000 + second * 1000), at);
        }
        let (sample, due) = (25 * eld::RATE, Duration::from_secs(25) + 80 * MS);
        assert!(lineup.is_early(sample, start + due - MS));
        assert!(!lineup.is_early(sample, start + due + MS));
    }

    /// The old, quicker delay would otherwise hide the new one for 10 to 20 s.
    #[test]
    fn sound_follows_a_sender_clock_that_restarts() {
        let (mut lineup, picture, start) = lineup(30 * MS, 0, stamp(100_000));
        let restart = start + Duration::from_secs(1);
        picture.shown(stamp(5_000), restart + 30 * MS);
        assert!(lineup.sync(&sync(eld::RATE, stamp(5_000))));
        assert!(lineup.is_early(eld::RATE, restart + 29 * MS));
        assert!(!lineup.is_early(eld::RATE, restart + 31 * MS));
    }

    #[test]
    fn one_frame_from_the_future_does_not_unsettle_the_sound() {
        let (lineup, picture, start) = lineup(30 * MS, 0, stamp(100_000));
        for wrong in [stamp(102_000), u64::MAX] {
            picture.shown(wrong, start + 63 * MS);
            picture.shown(stamp(100_067), start + 97 * MS);
            assert!(lineup.is_early(4410, start + 129 * MS));
            assert!(!lineup.is_early(4410, start + 131 * MS));
        }
    }

    #[test]
    fn a_delay_that_rises_for_good_is_followed_within_20_seconds() {
        for change in [1, 5, 9, 11, 15, 19] {
            let (lineup, picture, start) = lineup(30 * MS, 0, stamp(100_000));
            for tenth in 1..=(change + 20) * 10 + 1 {
                let delay = if tenth < change * 10 { 30 } else { 330 };
                let at = start + Duration::from_millis(tenth * 100 + delay);
                picture.shown(stamp(100_000 + tenth * 100), at);
            }
            let second = change + 21;
            let due = start + Duration::from_secs(second) + 330 * MS;
            let sample = second as u32 * eld::RATE;
            assert!(lineup.is_early(sample, due - MS), "{change}");
            assert!(!lineup.is_early(sample, due + MS), "{change}");
        }
    }

    #[test]
    fn sound_keeps_its_timing_while_no_pictures_arrive() {
        let (lineup, picture, start) = lineup(30 * MS, 0, stamp(100_000));
        let (sample, hour) = (3600 * eld::RATE, Duration::from_secs(3600));
        assert!(lineup.is_early(sample, start + hour + 29 * MS));
        assert!(!lineup.is_early(sample, start + hour + 31 * MS));
        // The first picture after a pause may be slow. It does not count alone.
        picture.shown(stamp(3_700_000), start + hour + 230 * MS);
        assert!(!lineup.is_early(sample, start + hour + 31 * MS));
    }
}
