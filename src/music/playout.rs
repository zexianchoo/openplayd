//! Packet deadlines on the pause-aware clock supplied by the connection.
use super::{Alac, Encoded, FORMAT, Pcm, Sink};
use crate::media::{
    Audio, AudioFrame, AudioSink, Clock, Config, RtpPacket, sealed_audio::DATAGRAM_LIMIT,
};
use crate::output::{
    gain::{Gain, Settings},
    routing::Sync as MusicSync,
};
use cidermill_airplay::audio::AlacConfig;
use std::{collections::VecDeque, io, time::Duration};

const ORDER: Config = Config {
    clock_rate: FORMAT.sample_rate,
    max_packets: 32,
    max_bytes: 32 * DATAGRAM_LIMIT,
    max_wait: Duration::from_millis(40),
};
/// Leave the reorder window ahead of the first audible deadline.
const HOLD: Duration = Duration::from_millis(60);
const HELD: usize = 64;

struct Schedule {
    sync: MusicSync,
    limit: usize,
    frames: VecDeque<AudioFrame>,
    full: bool,
}

impl Schedule {
    fn new(sync: MusicSync) -> Self {
        // At most 126 extra 352-sample packets for the largest (+999 ms)
        // offset. Sender timestamps never change the admission bound.
        let ms = sync.milliseconds().unwrap_or_default().max(0) as u32;
        let extra = (ms * FORMAT.sample_rate).div_ceil(1000 * FORMAT.frames_per_packet);
        Self {
            sync,
            limit: HELD + extra as usize,
            frames: VecDeque::new(),
            full: false,
        }
    }
}

impl AudioSink for Schedule {
    fn write(&mut self, mut frame: AudioFrame) {
        if self.frames.len() == self.limit {
            self.full = true;
        } else {
            // Off disables the optional offset, not the transport reorder hold.
            let base = frame.playout.saturating_add(HOLD);
            frame.playout = self.sync.deadline(base).unwrap_or(base);
            self.frames.push_back(frame);
        }
    }
}

pub(super) struct Playout<'a> {
    clock: &'a dyn Clock,
    audio: Audio<'a, Schedule>,
    decoder: Alac,
    cookie: [u8; 24],
    boundary: Option<(u16, u32)>,
    pub gain: Gain,
    pub sink: Box<dyn Sink>,
    media: Option<crate::telemetry::MediaSession>,
}

impl<'a> Playout<'a> {
    pub fn new(
        clock: &'a dyn Clock,
        sink: Box<dyn Sink>,
        gain: Settings,
        sync: MusicSync,
    ) -> io::Result<Self> {
        let audio = Audio::new(clock, Schedule::new(sync), ORDER)
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let cookie = AlacConfig::for_format(&FORMAT)
            .map_err(|_| io::ErrorKind::Unsupported)?
            .magic_cookie();
        Ok(Self {
            clock,
            audio,
            decoder: Alac::new()?,
            cookie,
            boundary: None,
            gain: Gain::new(gain),
            sink,
            media: None,
        })
    }

    pub fn with_metrics(mut self, metrics: Option<&crate::telemetry::Metrics>) -> Self {
        self.media = metrics.map(|m| m.media(crate::session::ownership::Route::Music));
        self
    }

    pub fn push(&mut self, packet: RtpPacket<'_>) -> bool {
        if packet.payload.len() > DATAGRAM_LIMIT {
            return false;
        }
        // A datagram can still have been in flight at FLUSH. Require both
        // coordinates of the new fixed-size timeline, including over wrap.
        if let Some((seq, time)) = self.boundary {
            let ticks = packet.timestamp.wrapping_sub(time);
            if ticks >= 1 << 31
                || !ticks.is_multiple_of(FORMAT.frames_per_packet)
                || seq.wrapping_add((ticks / FORMAT.frames_per_packet) as u16) != packet.sequence
            {
                return false;
            }
        }
        self.audio.push(self.audio.generation(), packet).is_ok()
    }

    pub fn flush(&mut self, sequence: u16, timestamp: u32) -> io::Result<()> {
        self.audio.flush_from(sequence);
        let schedule = self.audio.sink_mut();
        *schedule = Schedule::new(schedule.sync);
        self.boundary = Some((sequence, timestamp));
        self.decoder = Alac::new()?;
        self.sink.reset(self.audio.generation())
    }

    pub fn poll(&mut self, current: impl Fn() -> bool) -> io::Result<()> {
        self.audio.poll();
        if self.audio.sink().full {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        // One callback per grant check, even after a scheduling stall.
        let frames = &mut self.audio.sink_mut().frames;
        let Some(frame) = frames.pop_front_if(|f| f.playout <= self.clock.now()) else {
            return Ok(());
        };
        if !current() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.sink.encoded(Encoded {
            generation: frame.generation,
            sequence: frame.sequence,
            timestamp: frame.timestamp,
            cookie: self.cookie,
            duration_samples: FORMAT.frames_per_packet,
            bytes: &frame.payload,
        });
        let mut samples = self.decoder.decode(&frame.payload)?;
        self.gain
            .apply(&mut samples)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        if !current() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.sink.write(Pcm {
            generation: frame.generation,
            sequence: frame.sequence,
            timestamp: frame.timestamp,
            samples: &samples,
            playout: frame.playout,
            lost: self.audio.stats().lost,
        })?;
        if let Some(media) = &self.media {
            media.metrics.pcm(samples.len());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::VirtualClock;
    use std::sync::mpsc;

    const RAMP: &[u8] = include_bytes!("../../tests/fixtures/music/ramp.alac");
    type Heard = (u64, u16, Duration, u64);
    struct Memory(mpsc::SyncSender<Heard>);
    impl Sink for Memory {
        fn write(&mut self, frame: Pcm<'_>) -> io::Result<()> {
            self.0
                .try_send((frame.generation, frame.sequence, frame.playout, frame.lost))
                .map_err(|_| io::ErrorKind::WouldBlock.into())
        }
    }

    fn packet(sequence: u16) -> RtpPacket<'static> {
        RtpPacket {
            sequence,
            timestamp: u32::from(sequence.wrapping_add(2)) * 352,
            payload: RAMP,
        }
    }

    #[test]
    fn telemetry_counts_only_due_successful_pcm_and_one_stream_across_flush() {
        let metrics = crate::telemetry::Metrics::default();
        let clock = VirtualClock::default();
        let (send, _recv) = mpsc::sync_channel(1);
        let mut audio = Playout::new(
            &clock,
            Box::new(Memory(send)),
            Settings::default(),
            MusicSync::Off,
        )
        .unwrap()
        .with_metrics(Some(&metrics));
        assert_eq!(metrics.snapshot().music.active, 1);
        assert!(audio.push(packet(0)));
        audio.poll(|| true).unwrap();
        assert_eq!(metrics.snapshot().audio_output_samples_total, 0);
        clock.advance(HOLD);
        audio.poll(|| true).unwrap();
        assert_eq!(metrics.snapshot().audio_output_samples_total, 352 * 2);
        audio.flush(1, packet(1).timestamp).unwrap();
        assert!(audio.push(packet(1)));
        clock.advance(HOLD);
        assert_eq!(
            audio.poll(|| true).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(audio);
        let s = metrics.snapshot();
        assert_eq!(s.audio_output_samples_total, 352 * 2);
        assert_eq!(
            (s.music.active, s.music.starts_total, s.music.ends_total),
            (0, 1, 1)
        );
    }

    #[test]
    fn one_gap_at_wrap_then_late_and_flush() {
        let clock = VirtualClock::default();
        let (send, recv) = mpsc::sync_channel(4);
        let mut audio = Playout::new(
            &clock,
            Box::new(Memory(send)),
            Settings::default(),
            MusicSync::Off,
        )
        .unwrap();
        audio.push(packet(65534));
        audio.push(packet(0));
        audio.push(packet(0));
        clock.advance(HOLD);
        audio.poll(|| true).unwrap();
        assert_eq!(recv.try_recv().unwrap(), (0, 65534, HOLD, 1));
        assert!(recv.try_recv().is_err());
        audio.push(packet(65535));
        clock.advance(Duration::from_millis(16));
        audio.poll(|| true).unwrap();
        assert_eq!(
            recv.try_recv().unwrap(),
            (0, 0, HOLD + Duration::from_nanos(15_963_718), 1)
        );
        audio.push(packet(1));
        audio.push(packet(3));
        audio.flush(8, 3520).unwrap();
        audio.push(packet(2));
        audio.push(packet(8));
        clock.advance(HOLD);
        audio.poll(|| true).unwrap();
        assert_eq!(recv.try_recv().unwrap().0, 1);
        assert!(recv.try_recv().is_err());
    }

    #[test]
    fn music_sync_shifts_the_deadline_once_and_retains_it_after_flush() {
        for (sync, due_ms) in [
            (MusicSync::Off, 60),
            (MusicSync::ON, 60),
            (MusicSync::offset(-20).unwrap(), 40),
            (MusicSync::offset(40).unwrap(), 100),
            (MusicSync::offset(999).unwrap(), 1059),
        ] {
            let clock = VirtualClock::default();
            let (send, recv) = mpsc::sync_channel(1);
            let mut audio =
                Playout::new(&clock, Box::new(Memory(send)), Settings::default(), sync).unwrap();
            let wait = Duration::from_millis(due_ms);
            for generation in 0..=1 {
                let due = clock.now() + wait;
                assert!(audio.push(packet(0)));
                if due_ms == 1059 {
                    // One second of valid traffic needs more than 64 slots.
                    for seq in 1..=125 {
                        assert!(audio.push(packet(seq)));
                    }
                }
                clock.advance(wait - Duration::from_nanos(1));
                audio.poll(|| true).unwrap();
                assert!(recv.try_recv().is_err());
                clock.advance(Duration::from_nanos(1));
                audio.poll(|| true).unwrap();
                assert_eq!(recv.try_recv().unwrap(), (generation, 0, due, 0));
                audio.flush(0, packet(0).timestamp).unwrap();
            }
        }
    }

    #[test]
    fn blocked_sink_and_full_schedule_fail_closed() {
        let clock = VirtualClock::default();
        let (send, _recv) = mpsc::sync_channel(0);
        let mut audio = Playout::new(
            &clock,
            Box::new(Memory(send)),
            Settings::default(),
            MusicSync::Off,
        )
        .unwrap();
        audio.push(packet(0));
        clock.advance(HOLD);
        assert_eq!(
            audio.poll(|| true).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        for seq in 1..=HELD as u16 + 1 {
            audio.push(packet(seq));
        }
        assert_eq!(
            audio.poll(|| true).unwrap_err().kind(),
            io::ErrorKind::OutOfMemory
        );
        assert_eq!(audio.audio.sink().frames.len(), HELD);
    }
}
