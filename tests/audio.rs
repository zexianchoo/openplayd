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

/// A pipe cannot receive a PIN. A valid invocation has to reach that guard,
/// and a malformed one must fail earlier. Neither can advertise or open a sink.
#[cfg(all(feature = "discovery", feature = "mirroring"))]
#[test]
fn routing_cli_rejects_bad_gain_and_latency_before_any_device_action() {
    for (tail, valid) in [
        (
            &[
                "--volume",
                "0.5",
                "--gain-db",
                "-40:0",
                "--taper",
                "--ceiling-db",
                "-12",
                "--latency",
                "0.5",
                "--mirror-sync",
                "+40",
            ][..],
            true,
        ),
        (&["--volume", "NaN"], false),
        (&["--gain-db", "-4:-4"], false),
        (&["--latency", "10.01"], false),
        (&["--mirror-sync", "-1000"], false),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_openplayd"))
            .args([
                "--mirror",
                "--bind",
                "127.0.0.1:0",
                "--null-sound",
                "--null-video",
            ])
            .args(tail)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(if valid { "terminal" } else { "usage:" }));
        assert!(!stderr.contains("127.0.0.1"));
    }
}

#[test]
fn routing_shifts_independent_clocks_not_reported_latency() {
    use openplayd::output::routing::{Routing, Sync, Video};
    let mut routing = Routing::default();
    let at = 2000 * MS;
    assert_eq!(routing.latency_micros(), 250_000);
    assert_eq!(routing.music.deadline(at), None);
    assert_eq!(routing.mirror_clock().deadline(at), Some(at));
    routing = routing.with_latency(0.5).unwrap();
    assert_eq!(routing.latency_micros(), 500_000);
    assert_eq!(routing.mirror_clock().deadline(at), Some(at));
    routing.music = Sync::offset(40).unwrap();
    routing.mirror = Sync::offset(-20).unwrap();
    assert_eq!(routing.music.deadline(at), Some(2040 * MS));
    assert_eq!(routing.mirror_clock().deadline(at), Some(1980 * MS));
    routing.video = Video::Suppressed;
    assert_eq!(routing.mirror_clock().deadline(at), None);
    assert_eq!(routing.music.deadline(at), Some(2040 * MS));
    routing.music = Sync::Off;
    assert_eq!(routing.music.deadline(at), None);
    for seconds in [-0.001, 10.001, f64::NAN, f64::INFINITY] {
        assert!(routing.with_latency(seconds).is_err());
    }
    assert_eq!(
        routing.with_latency(10.0).unwrap().latency_micros(),
        10_000_000
    );
    for ms in [-1000, 1000, i16::MIN, i16::MAX] {
        assert!(Sync::offset(ms).is_err());
    }
    assert_eq!(
        Sync::offset(-999).unwrap().deadline(2 * MS),
        Some(Duration::ZERO)
    );
}

#[test]
fn gain_curve_measures_initial_sender_and_effective_db() {
    use openplayd::output::gain::{Gain, MUTE, Settings};
    let sample = |gain: Gain| {
        let mut bytes = 10_000i16.to_le_bytes();
        gain.apply(&mut bytes).unwrap();
        i16::from_le_bytes(bytes)
    };
    for (low, high, taper, ceiling, expected, db) in [
        (-30.0, 0.0, false, 0.0, 1778, -15.0),
        (-30.0, 0.0, true, 0.0, 3162, -10.0),
        (-40.0, 0.0, false, 0.0, 1000, -20.0),
        (-40.0, 0.0, true, -12.0, 2512, -12.0),
        (-10.0, 0.0, true, 0.0, 5623, -5.0),
        (-40.0, 6.0, true, 0.0, 6310, -4.0),
    ] {
        let settings = Settings::from_fraction(0.5, ceiling)
            .unwrap()
            .with_curve(low, high, taper)
            .unwrap();
        let mut gain = Gain::new(settings);
        assert_eq!(gain.sender_db(), -15.0);
        assert_eq!(gain.effective_db(), db);
        assert_eq!(sample(gain), expected);
        for level in [0.0, -30.0, MUTE, -15.0] {
            gain.set(level).unwrap();
            assert_eq!(
                sample(gain),
                if level == 0.0 && ceiling < 0.0 {
                    2512
                } else if level == 0.0 {
                    10000
                } else if level == -15.0 {
                    expected
                } else {
                    0
                }
            );
        }
        assert_eq!(sample(Gain::new(settings)), expected);
    }
    let mute = Gain::new(Settings::from_fraction(0.0, 0.0).unwrap());
    assert_eq!((mute.sender_db(), sample(mute)), (MUTE, 0));
    for invalid in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
        assert!(Settings::from_fraction(invalid, 0.0).is_err());
    }
    for (low, high) in [
        (-6.0, -6.0),
        (0.0, 1.0),
        (-6.0, -8.0),
        (f64::NAN, 0.0),
        (-1.0, f64::INFINITY),
    ] {
        assert!(Settings::default().with_curve(low, high, true).is_err());
    }
}

#[test]
fn volume_ramp_is_per_owner_bounded_and_transactional() {
    use openplayd::output::gain::{Gain, Settings};
    let settings = Settings::new(-6.0, -12.0).unwrap();
    let mut limited = Gain::new(settings);
    let mut other = Gain::new(Settings::default());
    let raw: Vec<u8> = (-12_000i16..=12_000).flat_map(i16::to_le_bytes).collect();
    for db in [-6, -144, -6, -30, 0] {
        let body = format!("volume: {db}\r\n");
        assert_eq!(limited.parameter(true, body.as_bytes()), Ok(None));
        assert_eq!(other.parameter(true, body.as_bytes()), Ok(None));
        for (gain, applied) in [(&mut limited, db.min(-12)), (&mut other, db)] {
            let read = format!("volume: {applied}.0\r\n").into_bytes();
            assert_eq!(gain.parameter(false, b"volume\r\n"), Ok(Some(read)));
            let mut pcm = raw.clone();
            gain.apply(&mut pcm).unwrap();
            for (expected, &sample) in (-12_000..=12_000).zip(pcm.as_chunks::<2>().0) {
                let value = if db <= -30 {
                    0.0
                } else {
                    f64::from(expected) * 10f64.powf(f64::from(applied) / 20.0)
                };
                assert_eq!(i16::from_le_bytes(sample), value.round() as i16);
            }
        }
    }
    let mut truncated = [11, 22, 33];
    assert!(limited.apply(&mut truncated).is_err());
    assert_eq!(truncated, [11, 22, 33]);
    for db in [1.0, -31.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(limited.set(db).is_err());
        assert_eq!(limited.effective_db(), -12.0);
        assert!(Settings::new(db, 0.0).is_err());
    }
    assert!(limited.parameter(true, &[b'0'; 1025]).is_err());
    limited.set(-144.0).unwrap();
    assert_eq!(Gain::new(settings).effective_db(), -12.0);
}
