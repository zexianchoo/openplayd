//! T5 paired clear fixtures. No device, wire parser, or external sender.
use openplayd::{
    media::{
        AudioFrame, AudioSink, Clock, Config, DropReason, NullSink, RtpPacket, VirtualClock,
        av::{Av, Error},
        video::{self, Format, Fragment, Limits, Progress},
    },
    output::{Frame, NullVideo, Status, VideoSink},
};
use std::time::Duration;

const MS: Duration = Duration::from_millis(1);
const AUDIO: Config = Config {
    clock_rate: 1000,
    max_packets: 3,
    max_bytes: 12,
    max_wait: Duration::from_millis(10),
};
const VIDEO: Limits = Limits {
    frames: 2,
    bytes: 16,
};
const TONE: &[u8] = &[0, 1, 0, 255]; // Two mono S16LE samples: +256, -256.
const FLASH: &[u8] = &[255, 255, 255, 255, 0, 255, 0, 255];
fn tone(n: u16) -> RtpPacket<'static> {
    RtpPacket {
        sequence: n,
        timestamp: u32::from(n) * 1000,
        payload: TONE,
    }
}
fn flash(generation: u64, n: u16) -> Fragment<'static> {
    Fragment {
        generation,
        sequence: n.into(),
        pts: Duration::from_secs(n.into()),
        sync: true,
        format: Format {
            width: 2,
            height: 1,
        },
        offset: 0,
        data: FLASH,
    }
}

#[test]
fn future_samples_pause_together_and_flush_discards_both_queues() {
    let clock = VirtualClock::default();
    clock.advance(MS * 500);
    let mut av = Av::new(
        &clock,
        NullSink::default(),
        NullVideo::default(),
        AUDIO,
        VIDEO,
    )
    .unwrap();
    av.push_audio(0, tone(0)).unwrap();
    av.push_video(flash(0, 0)).unwrap();
    av.poll().unwrap();
    av.push_audio(0, tone(1)).unwrap();
    av.push_video(flash(0, 1)).unwrap();
    clock.advance(MS * 999);
    assert_eq!(av.poll().unwrap().video, Progress::Idle);
    av.set_paused(true).unwrap();
    clock.advance(MS * 5000);
    av.poll().unwrap();
    av.set_paused(false).unwrap();
    av.poll().unwrap();
    assert_eq!(av.audio_sink().unwrap().packets, 1);
    assert_eq!(av.video_sink().presented, 1);
    clock.advance(MS);
    let due = av.poll().unwrap();
    assert_eq!(due.audio, Some(1));
    assert_eq!(due.video, Progress::Presented);
    av.push_audio(0, tone(2)).unwrap();
    av.push_audio(0, tone(4)).unwrap();
    av.push_video(Fragment {
        data: &FLASH[..1],
        ..flash(0, 2)
    })
    .unwrap();
    assert_eq!(av.audio_queued(), (2, 8));
    assert_eq!(av.video_queued().bytes, 8);
    av.set_paused(true).unwrap();
    assert_eq!(av.flush().unwrap(), 1);
    assert_eq!(av.audio_queued(), (0, 0));
    assert_eq!(av.video_queued(), Limits::default());
    assert_eq!(
        av.push_audio(0, tone(3)),
        Err(Error::Audio(DropReason::StaleGeneration))
    );
    assert_eq!(
        av.push_video(flash(0, 3)),
        Err(Error::Video(video::Error::Late))
    );
    av.push_audio(1, tone(0)).unwrap();
    av.push_video(flash(1, 0)).unwrap();
    assert_eq!(av.poll().unwrap().audio, Some(0));
    assert_eq!(av.audio_sink().unwrap().packets, 3);
    assert_eq!(av.video_sink().presented, 3);
    av.close().unwrap();
    av.close().unwrap();
    assert!(av.video_sink().stopped && av.audio_sink().is_none());
    assert_eq!(av.push_audio(1, tone(1)), Err(Error::Closed));
    assert_eq!(av.push_video(flash(1, 1)), Err(Error::Closed));
}

#[test]
fn reordered_and_scheduled_audio_share_one_byte_budget() {
    let clock = VirtualClock::default();
    let config = Config {
        max_bytes: 8,
        ..AUDIO
    };
    let mut av = Av::new(
        &clock,
        NullSink::default(),
        NullVideo::default(),
        config,
        VIDEO,
    )
    .unwrap();
    av.push_audio(0, tone(0)).unwrap();
    av.push_audio(0, tone(2)).unwrap();
    assert_eq!(av.audio_queued(), (2, 8));
    assert_eq!(av.push_audio(0, tone(1)), Err(Error::AudioFull));
    assert_eq!(av.poll().unwrap().audio, Some(0));
    av.push_audio(0, tone(1)).unwrap();
    assert_eq!(av.audio_queued(), (2, 8));
    clock.advance(1000 * MS);
    assert_eq!(av.poll().unwrap().audio, Some(1));
    let fresh = av.flush().unwrap();
    av.push_audio(fresh, tone(80)).unwrap();
    av.push_video(flash(fresh, 0)).unwrap();
    let step = av.poll().unwrap();
    assert_eq!(step.audio, Some(80));
    assert_eq!(step.video, Progress::Presented);
    assert_eq!(av.audio_queued(), (0, 0));
}

#[test]
fn loss_deadline_and_slow_consumer_stay_bounded() {
    let clock = VirtualClock::default();
    let mut av = Av::new(
        &clock,
        NullSink::default(),
        NullVideo::default(),
        AUDIO,
        VIDEO,
    )
    .unwrap();
    av.push_audio(0, tone(0)).unwrap();
    av.push_video(flash(0, 0)).unwrap();
    av.poll().unwrap();
    av.push_audio(0, tone(2)).unwrap();
    assert_eq!(
        av.push_video(Fragment {
            sync: false,
            ..flash(0, 2)
        }),
        Err(Error::Video(video::Error::NeedSync))
    );
    clock.advance(10 * MS);
    assert_eq!(av.poll().unwrap().audio, None);
    assert_eq!(av.audio_stats().lost, 1);
    for n in 3..=4 {
        av.push_audio(0, tone(n)).unwrap();
        av.push_video(flash(0, n)).unwrap();
    }
    assert_eq!(av.push_audio(0, tone(5)), Err(Error::AudioFull));
    assert_eq!(
        av.push_video(flash(0, 5)),
        Err(Error::Video(video::Error::Full))
    );
    assert_eq!(av.audio_queued(), (3, 12));
    assert_eq!(av.video_queued(), VIDEO);
    clock.advance(2990 * MS);
    let step = av.poll().unwrap();
    assert_eq!(step.audio, Some(2));
    assert_eq!(step.video, Progress::Presented);
    assert_eq!(av.video_sink().last_pts, Some(3000 * MS));
    av.close().unwrap();
    assert_eq!(av.audio_queued(), (0, 0));
    assert_eq!(av.video_queued(), Limits::default());
}

struct AudioProbe<'a> {
    clock: &'a VirtualClock,
    sink: NullSink,
    marker: Option<(Duration, Duration)>,
}
impl AudioSink for AudioProbe<'_> {
    fn write(&mut self, frame: AudioFrame) {
        assert_eq!(frame.payload.as_ref(), TONE);
        self.marker = Some((frame.playout, self.clock.now()));
        self.sink.write(frame);
    }
}
struct VideoProbe<'a> {
    clock: &'a VirtualClock,
    sink: NullVideo,
    marker: Option<(Duration, Duration)>,
    delay: Duration,
    fail_reset: bool,
}
impl VideoSink for VideoProbe<'_> {
    type Error = &'static str;
    fn format(&mut self, g: u64, pts: Duration, f: Format) -> Result<(), Self::Error> {
        self.sink.format(g, pts, f).unwrap();
        Ok(())
    }
    fn present(&mut self, frame: &Frame) -> Result<Status, Self::Error> {
        let now = self.clock.now();
        if now < frame.pts + self.delay {
            return Ok(Status::Stalled);
        }
        assert_eq!(frame.data, FLASH);
        self.marker = Some((frame.pts, now));
        Ok(self.sink.present(frame).unwrap())
    }
    fn set_paused(&mut self, paused: bool) -> Result<(), Self::Error> {
        self.sink.set_paused(paused).unwrap();
        Ok(())
    }
    fn reset(&mut self) -> Result<(), Self::Error> {
        if self.fail_reset {
            return Err("flush");
        }
        self.sink.reset().unwrap();
        Ok(())
    }
    fn stop(&mut self) -> Result<(), Self::Error> {
        self.sink.stop().unwrap();
        Ok(())
    }
}

fn p95(mut differences: Vec<Duration>) -> Duration {
    differences.sort_unstable();
    differences[(differences.len() * 95).div_ceil(100) - 1]
}

#[test]
fn paired_null_markers_and_failed_reset() {
    let clock = VirtualClock::default();
    let audio = AudioProbe {
        clock: &clock,
        sink: NullSink::default(),
        marker: None,
    };
    let video = VideoProbe {
        clock: &clock,
        sink: NullVideo::default(),
        marker: None,
        delay: MS * 12,
        fail_reset: true,
    };
    let mut av = Av::new(&clock, audio, video, AUDIO, VIDEO).unwrap();
    let mut offsets = Vec::new();
    for n in 0..1810 {
        av.push_audio(0, tone(n)).unwrap();
        av.push_video(flash(0, n)).unwrap();
        assert_eq!(av.audio_queued(), (1, 4));
        assert_eq!(
            av.video_queued(),
            Limits {
                frames: 1,
                bytes: 8
            }
        );
        let step = av.poll().unwrap();
        assert_eq!(step.audio, Some(n));
        assert_eq!(step.video, Progress::Stalled);
        clock.advance(12 * MS);
        assert_eq!(av.poll().unwrap().video, Progress::Presented);
        let (a, at) = av.audio_sink().unwrap().marker.unwrap();
        let (v, vt) = av.video_sink().marker.unwrap();
        assert_eq!(a, Duration::from_secs(n.into()));
        assert_eq!(a, v);
        if n >= 10 {
            offsets.push(at.abs_diff(vt));
        }
        clock.advance(988 * MS);
    }
    assert_eq!(av.audio_sink().unwrap().sink.packets, 1810);
    assert_eq!(av.video_sink().sink.presented, 1810);
    assert_eq!(offsets.len(), 1800);
    let delta = p95(offsets);
    eprintln!("paired null: 1800 pairs, 0 missed, p95={delta:?} (injected stall)");
    assert_eq!(delta, 12 * MS);
    av.push_audio(0, tone(1810)).unwrap();
    av.push_video(flash(0, 1810)).unwrap();
    assert_eq!(av.flush(), Err(Error::Video(video::Error::Sink("flush"))));
    assert!(av.audio_sink().is_none() && av.video_sink().sink.stopped);
    assert_eq!(av.audio_queued(), (0, 0));
    assert_eq!(av.video_queued(), Limits::default());
    assert!(matches!(av.poll(), Err(Error::Closed)));
}

#[cfg(feature = "gstreamer")]
mod native {
    use super::*;
    use gstreamer_app::{
        AppSink, AppSinkCallbacks,
        gst::{self, prelude::*},
    };
    use openplayd::output::gstreamer::{GstAudio, GstVideo};
    use std::{
        sync::mpsc::{Receiver, sync_channel},
        time::Instant,
    };

    // Both callbacks sample the same monotonic host clock at appsink, not at
    // enqueue. A one-slot channel and one outstanding pair bound the fixture.
    fn endpoint(expected: &'static [u8]) -> (AppSink, Receiver<(gst::ClockTime, Instant)>) {
        let (tx, rx) = sync_channel(1);
        let callbacks = AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let observed = Instant::now();
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Error)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                if buffer
                    .map_readable()
                    .map_err(|_| gst::FlowError::Error)?
                    .as_slice()
                    != expected
                {
                    return Err(gst::FlowError::Error);
                }
                tx.try_send((buffer.pts().ok_or(gst::FlowError::Error)?, observed))
                    .map_err(|_| gst::FlowError::Error)?;
                Ok(gst::FlowSuccess::Ok)
            })
            .build();
        let sink = AppSink::builder()
            .property("async", false)
            .sync(false)
            .max_buffers(1)
            .callbacks(callbacks)
            .build();
        (sink, rx)
    }

    #[test]
    fn native_paired_headless_callbacks() {
        paired(false);
    }

    #[test]
    #[ignore = "30 minutes plus 10 s warm-up, manual T7 headless test"]
    fn realtime_native_soak() {
        paired(true);
    }

    #[test]
    fn native_loss_jitter_and_two_second_outage() {
        gst::init().unwrap();
        let (audio, arx) = endpoint(TONE);
        let (video, vrx) = endpoint(FLASH);
        let clock = VirtualClock::default();
        let pcm = GstAudio::new(audio.clone().upcast(), AUDIO, 1).unwrap();
        let renderer = GstVideo::new(video.clone().upcast(), VIDEO).unwrap();
        let mut av = Av::new(&clock, pcm, renderer, AUDIO, VIDEO).unwrap();
        let mut seed = 42u32;
        let mut observed = 0;
        let mut recovering = false;
        let mut recoveries = 0;
        let mut max_recovery = Duration::ZERO;
        for n in 0..1800u16 {
            let due = Duration::from_secs(n.into());
            // Omit one marker per 100, plus an independent two-slot outage.
            if n % 100 == 42 || (600..602).contains(&n) {
                recovering = true;
                continue;
            }
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let arrival = due + MS * (seed % 61);
            clock.advance(arrival - clock.now());
            av.push_audio(0, tone(n)).unwrap();
            assert_eq!(av.audio_queued(), (1, 4));
            av.push_video(flash(0, n)).unwrap();
            assert_eq!(
                av.video_queued(),
                Limits {
                    frames: 1,
                    bytes: 8
                }
            );
            let mut step = av.poll().unwrap();
            assert_eq!(step.video, Progress::Presented);
            if recovering {
                assert_eq!(step.audio, None);
                clock.advance(AUDIO.max_wait);
                step = av.poll().unwrap();
                max_recovery = max_recovery.max(clock.now() - due);
                recoveries += 1;
                recovering = false;
            }
            assert_eq!(step.audio, Some(n));
            let (a, _) = arx.recv_timeout(Duration::from_secs(2)).unwrap();
            let (v, _) = vrx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(a, gst::ClockTime::from_seconds(n.into()));
            assert_eq!(v, a);
            observed += 1;
        }
        assert_eq!(
            (observed, recoveries, av.audio_stats().lost),
            (1780, 19, 20)
        );
        assert!(max_recovery <= MS * 70);
        assert_eq!(av.audio_queued(), (0, 0));
        assert_eq!(av.video_queued(), Limits::default());
        let start = Instant::now();
        av.close().unwrap();
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(2));
        assert_eq!(audio.current_state(), gst::State::Null);
        assert_eq!(video.current_state(), gst::State::Null);
        eprintln!(
            "impaired appsinks: {observed} pairs, 20 omitted, {recoveries} recoveries, max virtual recovery after next due slot={max_recovery:?}, close={elapsed:?}"
        );
    }

    struct WallClock(Instant);
    impl Clock for WallClock {
        fn now(&self) -> Duration {
            self.0.elapsed()
        }
    }

    fn paired(realtime: bool) {
        gst::init().unwrap();
        let (audio, arx) = endpoint(TONE);
        let (video, vrx) = endpoint(FLASH);
        let pcm = GstAudio::new(audio.clone().upcast(), AUDIO, 1).unwrap();
        let renderer = GstVideo::new(video.clone().upcast(), VIDEO).unwrap();
        let simulated = VirtualClock::default();
        let wall = WallClock(Instant::now());
        let clock: &dyn Clock = if realtime { &wall } else { &simulated };
        let mut av = Av::new(clock, pcm, renderer, AUDIO, VIDEO).unwrap();
        let start = clock.now();
        let mut offsets = Vec::new();
        for n in 0..1810 {
            let due = start + Duration::from_secs(n.into());
            if realtime {
                std::thread::sleep(due.saturating_sub(clock.now()));
                assert!(
                    clock.now() < due + Duration::from_secs(1),
                    "missed slot {n}"
                );
            }
            av.push_audio(0, tone(n)).unwrap();
            assert_eq!(av.audio_queued(), (1, 4));
            av.push_video(flash(0, n)).unwrap();
            assert_eq!(
                av.video_queued(),
                Limits {
                    frames: 1,
                    bytes: 8
                }
            );
            let step = av.poll().unwrap();
            assert_eq!(step.audio, Some(n));
            assert_eq!(step.video, Progress::Presented);
            let (a, at) = arx.recv_timeout(Duration::from_secs(2)).unwrap();
            let (v, vt) = vrx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(a, gst::ClockTime::from_seconds(n.into()));
            assert_eq!(a, v);
            if n >= 10 {
                offsets.push(at.max(vt).duration_since(at.min(vt)));
            }
            simulated.advance(Duration::from_secs(1));
            if realtime && n % 300 == 0 {
                eprintln!("observed marker {n} at {:?}", clock.now());
            }
        }
        if realtime {
            let end = start + Duration::from_secs(1810);
            std::thread::sleep(end.saturating_sub(clock.now()));
            eprintln!(
                "wall time {:?}, audio peak 1/4 B, video peak 1/8 B",
                clock.now() - start
            );
        }
        let start = Instant::now();
        av.close().unwrap();
        let elapsed = start.elapsed();
        assert_eq!(audio.current_state(), gst::State::Null);
        assert_eq!(video.current_state(), gst::State::Null);
        assert_eq!(offsets.len(), 1800);
        let delta = p95(offsets);
        eprintln!(
            "native appsink: 1800 pairs, 0 missed, callback p95={delta:?}, close={elapsed:?}"
        );
        assert!(delta <= 80 * MS && elapsed < Duration::from_secs(2));
    }
}

#[test]
fn session_requires_a_grant_and_closes_on_expiry() {
    use openplayd::{
        auth::{Decision, Provider},
        session::{State, av::Receiver},
    };
    struct Policy(Decision);
    impl Provider for Policy {
        fn poll(&mut self, _: Duration) -> std::task::Poll<Decision> {
            std::task::Poll::Ready(self.0)
        }
    }
    let clock = VirtualClock::default();
    let mut denied =
        Receiver::<_, NullSink, NullVideo>::connect(&clock, Policy(Decision::Denied), MS).unwrap();
    assert!(denied.start(|| panic!("unapproved factory")).is_err());
    assert_eq!(denied.state().unwrap(), State::Closed);
    let mut session = Receiver::connect(
        &clock,
        Policy(Decision::Granted {
            expires_at: MS * 500,
        }),
        MS * 10,
    )
    .unwrap();
    session
        .start(|| {
            Av::new(
                &clock,
                NullSink::default(),
                NullVideo::default(),
                AUDIO,
                VIDEO,
            )
        })
        .unwrap();
    session.audio(0, tone(0)).unwrap();
    session.video(flash(0, 0)).unwrap();
    let step = session.poll().unwrap();
    assert_eq!(step.audio, Some(0));
    assert_eq!(step.video, Progress::Presented);
    session.pause().unwrap();
    let next = session.flush().unwrap();
    assert_eq!(next, 1);
    assert!(session.audio(next, tone(1)).is_err());
    session.resume().unwrap();
    assert!(session.video(flash(0, 1)).is_err());
    session.audio(next, tone(1)).unwrap();
    session.video(flash(next, 0)).unwrap();
    clock.advance(MS * 500);
    assert!(session.poll().is_err());
    assert_eq!(session.state().unwrap(), State::Closed);
    session.close().unwrap();
}
