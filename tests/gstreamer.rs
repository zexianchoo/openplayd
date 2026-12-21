//! Native, headless A/V integration. No device selection or networking.
#![cfg(feature = "gstreamer")]
use gstreamer_app::{
    AppSink,
    gst::{self, prelude::*},
};
use openplayd::{
    media::video::{Error, Format, Fragment, Limits, Progress, Video},
    output::gstreamer::{GstError, GstVideo},
};
use std::time::{Duration, Instant};

fn setup() -> (Video<GstVideo>, AppSink) {
    gst::init().unwrap();
    let output = AppSink::builder()
        .property("async", false)
        .sync(false)
        .max_buffers(1)
        .build();
    let limits = Limits {
        frames: 1,
        bytes: 16,
    };
    let sink = GstVideo::new(output.clone().upcast(), limits).unwrap();
    (Video::new(sink, limits).unwrap(), output)
}

fn bars(generation: u64, sequence: u64, width: u16) -> Fragment<'static> {
    let pixels = &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
    Fragment {
        generation,
        sequence,
        format: Format { width, height: 1 },
        sync: true,
        pts: Duration::from_millis(sequence * 20),
        offset: 0,
        data: &pixels[..usize::from(width) * 4],
    }
}

#[test]
fn native_pixels_caps_timestamps_and_reset() {
    let (mut video, output) = setup();
    for part in [bars(0, 0, 2), bars(0, 1, 3), bars(1, 0, 2)] {
        if part.generation == 1 {
            video.push(bars(0, 2, 3)).unwrap();
            video.pump().unwrap();
            video.set_paused(true).unwrap();
            video.reset().unwrap();
        }
        video.push(part).unwrap();
        assert_eq!(video.pump(), Ok(Progress::Presented));
        let sample = output.try_pull_sample(gst::ClockTime::SECOND).unwrap();
        let caps = sample.caps().unwrap().structure(0).unwrap();
        assert_eq!(
            caps.get::<i32>("width").unwrap(),
            i32::from(part.format.width)
        );
        let buffer = sample.buffer().unwrap();
        assert_eq!(buffer.pts(), Some(part.pts.try_into().unwrap()));
        assert_eq!(buffer.map_readable().unwrap().as_slice(), part.data);
    }
    video.close().unwrap();
    assert_eq!(output.current_state(), gst::State::Null);
}

#[test]
fn native_stall_does_not_block_teardown() {
    let (mut video, output) = setup();
    // Never drain the one-sample appsink. The next in-flight buffer and
    // the one-slot appsrc exhaust all downstream capacity.
    for sequence in 0..4 {
        video.push(bars(0, sequence, 3)).unwrap();
        if video.pump().unwrap() == Progress::Stalled {
            break;
        }
    }
    assert_eq!(video.queued().frames, 1);
    let start = Instant::now();
    video.close().unwrap();
    let elapsed = start.elapsed();
    eprintln!("headless native stalled close: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(2));
    assert_eq!(output.current_state(), gst::State::Null);
}

#[test]
fn asynchronous_error_surfaces_even_when_idle() {
    let (mut video, output) = setup();
    gst::element_error!(output, gst::StreamError::Failed, ("synthetic failure"));
    assert_eq!(video.pump(), Err(Error::Sink(GstError::Bus)));
    assert_eq!(output.current_state(), gst::State::Null);
    assert_eq!(video.pump(), Err(Error::Closed));
}

#[test]
fn unrepresentable_pts_is_an_error_and_releases_pipeline() {
    let (mut video, output) = setup();
    video
        .push(Fragment {
            pts: Duration::MAX,
            ..bars(0, 0, 3)
        })
        .unwrap();
    assert_eq!(video.pump(), Err(Error::Sink(GstError::Timestamp)));
    assert_eq!(output.current_state(), gst::State::Null);
}

#[test]
fn drop_is_a_shutdown_safeguard() {
    let (video, output) = setup();
    drop(video);
    assert_eq!(output.current_state(), gst::State::Null);
}

mod paired {
    use super::*;
    use openplayd::{
        auth::{Decision, Provider},
        media::{
            Config, RtpPacket, VirtualClock,
            av::{Av, Error as MediaError},
        },
        output::gstreamer::GstAudio,
        session::{
            State,
            av::{Error as SessionError, Receiver},
        },
    };
    const CONFIG: Config = Config {
        clock_rate: 8000,
        max_packets: 1,
        max_bytes: 8,
        max_wait: Duration::from_millis(10),
    };
    const LIMITS: Limits = Limits {
        frames: 1,
        bytes: 16,
    };
    struct Grant;
    impl Provider for Grant {
        fn poll(&mut self, _: Duration) -> std::task::Poll<Decision> {
            std::task::Poll::Ready(Decision::Granted {
                expires_at: Duration::from_secs(30),
            })
        }
    }
    type Pair<'a> = Receiver<'a, Grant, GstAudio, GstVideo>;
    fn sink() -> AppSink {
        AppSink::builder()
            .property("async", false)
            .sync(false)
            .max_buffers(1)
            .build()
    }
    fn start(clock: &VirtualClock) -> (Pair<'_>, AppSink, AppSink) {
        gst::init().unwrap();
        let audio = sink();
        let video = sink();
        let mut session = Receiver::connect(clock, Grant, Duration::from_secs(1)).unwrap();
        session
            .start(|| {
                let pcm = GstAudio::new(audio.clone().upcast(), CONFIG, 2)
                    .map_err(MediaError::AudioOutput)?;
                let pixels = GstVideo::new(video.clone().upcast(), LIMITS)
                    .map_err(|e| MediaError::Video(Error::Sink(e)))?;
                Av::new(clock, pcm, pixels, CONFIG, LIMITS)
            })
            .unwrap();
        (session, audio, video)
    }
    fn packet(sequence: u16, payload: &[u8]) -> RtpPacket<'_> {
        RtpPacket {
            sequence,
            timestamp: u32::from(sequence) * 160,
            payload,
        }
    }
    fn check_audio(sink: &AppSink, n: u16, bytes: &[u8]) {
        let sample = sink.try_pull_sample(gst::ClockTime::SECOND).unwrap();
        let caps = sample.caps().unwrap().structure(0).unwrap();
        assert_eq!(caps.name(), "audio/x-raw");
        assert_eq!(caps.get::<&str>("format").unwrap(), "S16LE");
        assert_eq!(caps.get::<i32>("rate").unwrap(), 8000);
        assert_eq!(caps.get::<i32>("channels").unwrap(), 2);
        let buffer = sample.buffer().unwrap();
        assert_eq!(
            buffer.pts(),
            Some(gst::ClockTime::from_mseconds(u64::from(n) * 20))
        );
        assert_eq!(buffer.duration(), Some(gst::ClockTime::from_useconds(250)));
        assert_eq!(buffer.map_readable().unwrap().as_slice(), bytes);
    }
    #[test]
    fn pcm_timing_pause_flush_and_stop() {
        let clock = VirtualClock::default();
        let (mut session, a, v) = start(&clock);
        for n in 0..2 {
            let samples = [1, 2, 3, 4, 5, 6, 7, 8];
            session.audio(0, packet(n, &samples)).unwrap();
            session.video(bars(0, n.into(), 2)).unwrap();
            if n == 1 {
                assert_eq!(session.poll().unwrap().audio, None);
                clock.advance(Duration::from_millis(20));
            }
            let step = session.poll().unwrap();
            assert_eq!(step.audio, Some(n));
            assert_eq!(step.video, Progress::Presented);
            check_audio(&a, n, &samples);
            let sample = v.try_pull_sample(gst::ClockTime::SECOND).unwrap();
            assert_eq!(
                sample.buffer().unwrap().pts(),
                Some(gst::ClockTime::from_mseconds(u64::from(n) * 20))
            );
        }
        // Leave old samples in both downstream queues before resetting.
        session.audio(0, packet(2, &[2; 8])).unwrap();
        session.video(bars(0, 2, 2)).unwrap();
        clock.advance(Duration::from_millis(20));
        session.poll().unwrap();
        session.pause().unwrap();
        assert_eq!(session.flush().unwrap(), 1);
        for sink in [&a, &v] {
            assert_eq!(sink.current_state(), gst::State::Paused);
        }
        session.resume().unwrap();
        assert!(session.audio(0, packet(3, &[3; 8])).is_err());
        session.audio(1, packet(10, &[9; 8])).unwrap();
        session.video(bars(1, 0, 3)).unwrap();
        assert_eq!(session.poll().unwrap().audio, Some(10));
        check_audio(&a, 0, &[9; 8]);
        let fresh = v.try_pull_sample(gst::ClockTime::SECOND).unwrap();
        assert_eq!(fresh.buffer().unwrap().pts(), Some(gst::ClockTime::ZERO));
        session.close().unwrap();
        session.close().unwrap();
        for sink in [&a, &v] {
            assert_eq!(sink.current_state(), gst::State::Null);
        }
    }
    #[test]
    fn audio_backpressure_retains_head_then_retries_once() {
        let clock = VirtualClock::default();
        let (mut session, a, v) = start(&clock);
        let mut stalled = None;
        for n in 0..4 {
            session.audio(0, packet(n, &[n as u8; 8])).unwrap();
            clock.advance(Duration::from_millis(20));
            let step = session.poll().unwrap();
            if step.audio_stalled {
                assert_eq!(step.audio, None);
                stalled = Some(n);
                break;
            }
            assert_eq!(step.audio, Some(n));
        }
        let n = stalled.expect("a bounded undrained appsink must backpressure appsrc");
        assert!(matches!(
            session.audio(0, packet(n + 1, &[0; 8])),
            Err(SessionError::Media(MediaError::AudioFull))
        ));
        for i in 0..n {
            check_audio(&a, i, &[i as u8; 8]);
        }
        assert_eq!(session.poll().unwrap().audio, Some(n));
        check_audio(&a, n, &[n as u8; 8]);
        assert_eq!(session.poll().unwrap().audio, None);
        drop(session);
        for sink in [&a, &v] {
            assert_eq!(sink.current_state(), gst::State::Null);
        }
    }
    #[test]
    fn bus_and_pcm_failures_close_both_streams() {
        let clock = VirtualClock::default();
        for expected in [GstError::Bus, GstError::InvalidPcm] {
            let (mut session, a, v) = start(&clock);
            if expected == GstError::Bus {
                session.pause().unwrap();
                gst::element_error!(a, gst::StreamError::Failed, ("synthetic audio error"));
            } else {
                session.audio(0, packet(0, &[1; 3])).unwrap();
            }
            assert!(matches!(
                session.poll(),
                Err(SessionError::Media(MediaError::AudioOutput(e))) if e == expected
            ));
            assert_eq!(session.state().unwrap(), State::Closed);
            for sink in [&a, &v] {
                assert_eq!(sink.current_state(), gst::State::Null);
            }
        }
    }

    #[test]
    fn simultaneous_bus_errors_still_stop_both_outputs() {
        let clock = VirtualClock::default();
        let (mut session, a, v) = start(&clock);
        gst::element_error!(a, gst::StreamError::Failed, ("audio fault"));
        gst::element_error!(v, gst::StreamError::Failed, ("video fault"));
        assert!(matches!(
            session.pause(),
            Err(SessionError::Media(MediaError::BothOutputs(
                GstError::Bus,
                Error::Sink(GstError::Bus)
            )))
        ));
        assert_eq!(session.state().unwrap(), State::Closed);
        for sink in [&a, &v] {
            assert_eq!(sink.current_state(), gst::State::Null);
        }
    }

    #[test]
    fn pcm_limits_and_rate_mismatch_reject_invalid_setup() {
        gst::init().unwrap();
        for channels in [0, 3] {
            assert!(matches!(
                GstAudio::new(sink().upcast(), CONFIG, channels),
                Err(GstError::InvalidPcm)
            ));
        }
        for invalid in [
            Config {
                max_packets: 0,
                ..CONFIG
            },
            Config {
                max_bytes: 3,
                ..CONFIG
            },
        ] {
            assert!(matches!(
                GstAudio::new(sink().upcast(), invalid, 2),
                Err(GstError::InvalidLimits)
            ));
        }
        let clock = VirtualClock::default();
        let a = sink();
        let v = sink();
        let pcm = GstAudio::new(a.clone().upcast(), CONFIG, 1).unwrap();
        let pixels = GstVideo::new(v.clone().upcast(), LIMITS).unwrap();
        let other = Config {
            clock_rate: 16000,
            ..CONFIG
        };
        assert!(matches!(
            Av::new(&clock, pcm, pixels, other, LIMITS),
            Err(MediaError::AudioOutput(GstError::InvalidPcm))
        ));
        for sink in [&a, &v] {
            assert_eq!(sink.current_state(), gst::State::Null);
        }
    }

    #[test]
    fn mono_byte_pressure_allows_video_and_immediate_shutdown() {
        gst::init().unwrap();
        let clock = VirtualClock::default();
        let a = sink();
        let v = sink();
        // Only the byte limit can bind here. No drain before shutdown.
        let config = Config {
            max_packets: 8,
            ..CONFIG
        };
        let pcm = GstAudio::new(a.clone().upcast(), config, 1).unwrap();
        let pixels = GstVideo::new(v.clone().upcast(), LIMITS).unwrap();
        let mut av = Av::new(&clock, pcm, pixels, config, LIMITS).unwrap();
        for n in 0..4 {
            av.push_audio(0, packet(n, &[1; 8])).unwrap();
            clock.advance(Duration::from_millis(20));
            if av.poll().unwrap().audio_stalled {
                break;
            }
        }
        assert_eq!(av.audio_queued(), (1, 8));
        av.push_video(bars(0, 0, 2)).unwrap();
        assert_eq!(av.poll().unwrap().video, Progress::Presented);
        let start = Instant::now();
        av.close().unwrap();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(av.audio_queued(), (0, 0));
        for sink in [&a, &v] {
            assert_eq!(sink.current_state(), gst::State::Null);
        }
    }
}
