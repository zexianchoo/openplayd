//! T4: generated mono PCM, with no network, decoder, wall clock or device.
use openplayd::media::{
    Audio, AudioFrame, AudioSink, Config, DropReason, NullSink, RtpPacket, VirtualClock,
};
use std::time::Duration;

const MS: Duration = Duration::from_millis(1);
const CONFIG: Config = Config {
    clock_rate: 8_000,
    max_packets: 4,
    max_bytes: 64,
    max_wait: Duration::from_millis(10),
};

// Eight 16-bit samples per millisecond. Timestamp and sequence both wrap at packet zero.
fn pcm(sequence: u16) -> [u8; 16] {
    std::array::from_fn(|i| {
        sequence
            .wrapping_mul(8)
            .wrapping_add((i / 2) as u16)
            .to_le_bytes()[i % 2]
    })
}

fn send<S: AudioSink>(audio: &mut Audio<'_, S>, sequence: u16) -> Result<(), DropReason> {
    audio.push(
        audio.generation(),
        RtpPacket {
            sequence,
            timestamp: (sequence as i16 as u32).wrapping_mul(8),
            payload: &pcm(sequence),
        },
    )
}

#[derive(Default)]
struct Trace {
    frames: Vec<AudioFrame>,
    null: NullSink,
}

impl AudioSink for Trace {
    fn write(&mut self, frame: AudioFrame) {
        self.frames.push(frame.clone());
        self.null.write(frame);
    }
}

#[test]
fn reorders_across_both_wraps_and_delivers_each_payload_once() {
    let clock = VirtualClock::default();
    let mut audio = Audio::new(&clock, Trace::default(), CONFIG).unwrap();
    send(&mut audio, 65534).unwrap();
    send(&mut audio, 0).unwrap();
    assert_eq!(audio.sink().null.packets, 1);
    clock.advance(2 * MS);
    send(&mut audio, 65535).unwrap();
    assert_eq!(send(&mut audio, 0), Err(DropReason::Late));
    send(&mut audio, 1).unwrap();

    let trace = audio.sink();
    assert_eq!((trace.null.packets, trace.null.bytes), (4, 64));
    for (i, sequence) in [65534, 65535, 0, 1].into_iter().enumerate() {
        let frame = &trace.frames[i];
        assert_eq!(frame.sequence, sequence);
        assert_eq!(frame.payload.as_ref(), pcm(sequence));
        assert_eq!(frame.playout, MS * i as u32);
        assert_eq!(frame.generation, audio.generation());
    }
    assert_eq!(audio.stats().lost, 0);
}

#[test]
fn missing_packet_expires_at_deadline_without_new_input() {
    let clock = VirtualClock::default();
    let mut audio = Audio::new(&clock, Trace::default(), CONFIG).unwrap();
    send(&mut audio, 65534).unwrap();
    send(&mut audio, 0).unwrap();
    clock.advance(9 * MS);
    assert_eq!(send(&mut audio, 0), Err(DropReason::Duplicate));
    send(&mut audio, 1).unwrap();
    audio.poll();
    assert_eq!(audio.sink().null.packets, 1);
    clock.advance(MS);
    audio.poll();
    assert_eq!(audio.stats().lost, 1);
    assert_eq!(send(&mut audio, 65535), Err(DropReason::Late));
    assert_eq!(audio.stats().late, 1);
    let output: Vec<_> = audio
        .sink()
        .frames
        .iter()
        .map(|f| (f.sequence, f.playout))
        .collect();
    assert_eq!(output, [(65534, Duration::ZERO), (0, 2 * MS), (1, 3 * MS)]);
}

#[test]
fn flush_discards_pending_and_in_flight_samples_and_resets_time() {
    let clock = VirtualClock::default();
    let mut audio = Audio::new(&clock, Trace::default(), CONFIG).unwrap();
    let old = audio.generation();
    send(&mut audio, 10).unwrap();
    send(&mut audio, 12).unwrap();
    clock.advance(MS);
    audio.flush();
    assert_ne!(audio.generation(), old);
    assert_eq!(audio.queued(), (0, 0));
    let delayed = RtpPacket {
        sequence: 11,
        timestamp: 88,
        payload: &pcm(11),
    };
    assert_eq!(audio.push(old, delayed), Err(DropReason::StaleGeneration));
    send(&mut audio, 1).unwrap();
    clock.advance(20 * MS);
    audio.poll();
    assert_eq!(audio.sink().null.packets, 2);
    let fresh = &audio.sink().frames[1];
    assert_eq!(fresh.sequence, 1);
    assert_eq!(fresh.generation, audio.generation());
    assert_eq!(fresh.playout, MS);
}

#[test]
fn full_window_still_allows_the_missing_packet_or_flush() {
    let clock = VirtualClock::default();
    let mut audio = Audio::new(&clock, NullSink::default(), CONFIG).unwrap();
    for round in 0..2 {
        send(&mut audio, 65533).unwrap();
        for (i, seq) in [2, 65535, 1, 0].into_iter().enumerate() {
            send(&mut audio, seq).unwrap();
            assert_eq!(audio.queued(), (i + 1, (i + 1) * 16));
        }
        assert_eq!(send(&mut audio, 3), Err(DropReason::OutsideWindow));
        assert_eq!(send(&mut audio, 1), Err(DropReason::Duplicate));
        assert_eq!(audio.queued(), (4, 64));
        if round == 0 {
            send(&mut audio, 65534).unwrap();
            assert_eq!(audio.sink().packets, 6);
            assert_eq!(audio.queued(), (0, 0));
        }
        clock.advance(CONFIG.max_wait);
        audio.flush();
        assert_eq!(audio.queued(), (0, 0));
    }
    assert_eq!(audio.sink().packets, 7);
    assert_eq!(audio.stats().lost, 0);
}

#[test]
fn rejected_payloads_do_not_anchor_or_grow_the_queue() {
    let clock = VirtualClock::default();
    let config = Config {
        max_bytes: 31,
        ..CONFIG
    };
    let mut audio = Audio::new(&clock, NullSink::default(), config).unwrap();
    for (payload, reason) in [
        (&[][..], DropReason::EmptyPayload),
        (&[0; 32], DropReason::ByteLimit),
    ] {
        let packet = RtpPacket {
            sequence: 90,
            timestamp: 0,
            payload,
        };
        assert_eq!(audio.push(audio.generation(), packet), Err(reason));
    }
    send(&mut audio, 0).unwrap();
    send(&mut audio, 2).unwrap();
    assert_eq!(send(&mut audio, 3), Err(DropReason::ByteLimit));
    assert_eq!(audio.queued(), (1, 16));
    send(&mut audio, 1).unwrap();
    assert_eq!(audio.queued(), (0, 0));
    assert_eq!(audio.sink().bytes, 48);
}

#[test]
fn arrival_at_deadline_cannot_rescue_loss_or_expire_a_younger_gap() {
    let clock = VirtualClock::default();
    let config = Config {
        max_packets: 5,
        ..CONFIG
    };
    let mut audio = Audio::new(&clock, Trace::default(), config).unwrap();
    send(&mut audio, 0).unwrap();
    send(&mut audio, 4).unwrap();
    clock.advance(9 * MS);
    send(&mut audio, 2).unwrap();
    send(&mut audio, 6).unwrap();
    clock.advance(MS);
    assert_eq!(send(&mut audio, 1), Err(DropReason::Late));
    assert_eq!(audio.stats().lost, 2);
    assert_eq!(audio.queued(), (1, 16));
    assert_eq!(audio.sink().frames[1].sequence, 2);
    assert_eq!(audio.sink().frames[2].sequence, 4);
    clock.advance(9 * MS);
    audio.poll();
    assert_eq!(audio.stats().lost, 3);
    assert_eq!(audio.sink().frames[3].sequence, 6);
}

#[test]
fn regressing_timestamp_does_not_corrupt_fractional_playout() {
    let clock = VirtualClock::default();
    let config = Config {
        clock_rate: 48_000,
        ..CONFIG
    };
    let mut audio = Audio::new(&clock, Trace::default(), config).unwrap();
    for (seq, timestamp) in [0, 1, 0, 2, 3].into_iter().enumerate() {
        let packet = RtpPacket {
            sequence: seq as u16,
            timestamp,
            payload: &[0, 0],
        };
        audio.push(audio.generation(), packet).unwrap();
    }
    assert_eq!(audio.stats().invalid_timestamps, 1);
    let times: Vec<_> = audio
        .sink()
        .frames
        .iter()
        .map(|f| f.playout.as_nanos())
        .collect();
    assert_eq!(times, [0, 20_833, 41_666, 62_500]);
}

#[test]
fn rejects_zero_limits_and_ambiguous_sequence_windows() {
    let clock = VirtualClock::default();
    for config in [
        Config {
            clock_rate: 0,
            ..CONFIG
        },
        Config {
            max_packets: 0,
            ..CONFIG
        },
        Config {
            max_packets: 32768,
            ..CONFIG
        },
        Config {
            max_bytes: 0,
            ..CONFIG
        },
        Config {
            max_wait: Duration::ZERO,
            ..CONFIG
        },
    ] {
        assert!(Audio::new(&clock, NullSink::default(), config).is_err());
    }
}
