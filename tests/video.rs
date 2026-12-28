use openplayd::{
    media::video::{Error, Format, Fragment, Limits, Progress, Video},
    output::{Frame, NullVideo, Status, VideoSink},
};
use std::{cell::Cell, time::Duration};

const LIMITS: Limits = Limits {
    frames: 2,
    bytes: 12,
};
const PIXEL: Format = Format {
    width: 1,
    height: 1,
};
fn part(sequence: u64, offset: usize, data: &[u8]) -> Fragment<'_> {
    Fragment {
        sequence,
        generation: 0,
        pts: Duration::from_millis(sequence),
        format: PIXEL,
        sync: true,
        offset,
        data,
    }
}

#[test]
fn every_split_is_owned_and_reserved_once() {
    for split in 1..4 {
        let mut video = Video::new(Probe::default(), LIMITS).unwrap();
        let mut pixel = [1, 2, 3, 4];
        video.push(part(0, 0, &pixel[..split])).unwrap();
        pixel[..split].fill(0);
        assert_eq!(
            video.queued(),
            Limits {
                frames: 1,
                bytes: 4
            }
        );
        assert_eq!(video.pump(), Ok(Progress::Idle));
        video.push(part(0, split, &pixel[split..])).unwrap();
        assert_eq!(video.pump(), Ok(Progress::Presented));
        assert_eq!(
            video.sink().seen,
            [Event::Format(0, PIXEL), Event::Pixel(0, [1, 2, 3, 4])]
        );
        assert_eq!(video.queued(), Limits::default());
    }
}

#[test]
fn malformed_partial_is_abandoned_and_loss_requires_sync() {
    let mut video = Video::new(NullVideo::default(), LIMITS).unwrap();
    for bad in [
        part(0, usize::MAX, &[2]),
        part(0, 0, &[2]),
        part(0, 1, &[]),
        part(0, 1, &[2; 4]),
        Fragment {
            pts: Duration::MAX,
            ..part(0, 1, &[2])
        },
        Fragment {
            sync: false,
            ..part(0, 1, &[2])
        },
        Fragment {
            format: Format {
                width: 2,
                height: 1,
            },
            ..part(0, 1, &[2])
        },
    ] {
        video
            .push(Fragment {
                generation: video.generation(),
                ..part(0, 0, &[1])
            })
            .unwrap();
        assert_eq!(
            video.push(Fragment {
                generation: video.generation(),
                ..bad
            }),
            Err(Error::InvalidFragment)
        );
        assert_eq!(video.queued(), Limits::default());
        video.reset().unwrap();
    }
    let generation = video.generation();
    let frame = |sequence, sync| Fragment {
        generation,
        sync,
        ..part(sequence, 0, &[9; 4])
    };
    video.push(frame(0, true)).unwrap();
    assert_eq!(video.push(frame(2, false)), Err(Error::NeedSync));
    assert_eq!(video.push(frame(3, false)), Err(Error::NeedSync));
    video.push(frame(4, true)).unwrap();
    assert_eq!(video.push(frame(1, true)), Err(Error::Late));
    assert_eq!(video.late_drops(), 1);
    assert_eq!(video.pump(), Ok(Progress::Presented));
    assert_eq!(video.pump(), Ok(Progress::Presented));
    assert_eq!(video.sink().presented, 2);
}

#[test]
fn reject_invalid_dimensions_and_bound_partial_and_complete_frames() {
    assert!(Video::new(NullVideo::default(), Limits::default()).is_err());
    let mut video = Video::new(NullVideo::default(), LIMITS).unwrap();
    let wide = |sequence, width| Fragment {
        format: Format { width, height: 1 },
        ..part(sequence, 0, &[1; 8])
    };
    assert_eq!(video.push(wide(0, 0)), Err(Error::InvalidFragment));
    assert_eq!(video.push(wide(1, u16::MAX)), Err(Error::TooLarge));
    video.push(wide(2, 2)).unwrap();
    assert_eq!(video.push(wide(3, 2)), Err(Error::Full));
    video.push(part(4, 0, &[2])).unwrap();
    assert_eq!(video.queued(), LIMITS);
    video.push(part(4, 1, &[2; 3])).unwrap();
    assert_eq!(video.push(part(5, 0, &[2; 4])), Err(Error::Full));
    video.pump().unwrap();
    assert_eq!(
        video.push(Fragment {
            sync: false,
            ..part(6, 0, &[3; 4])
        }),
        Err(Error::NeedSync)
    );
    video.push(part(7, 0, &[2; 4])).unwrap();
    assert_eq!(video.push(part(8, 0, &[3; 4])), Err(Error::Full));
    assert_eq!(
        video.queued(),
        Limits {
            frames: 2,
            bytes: 8
        }
    );
}

#[derive(Debug, PartialEq)]
enum Event {
    Format(u64, Format),
    Pixel(u64, [u8; 4]),
    Stop,
}
#[derive(Default)]
struct Probe {
    seen: Vec<Event>,
    stalled: Cell<bool>,
    fail: Cell<bool>,
}
impl VideoSink for Probe {
    type Error = &'static str;
    fn format(&mut self, generation: u64, _: Duration, format: Format) -> Result<(), Self::Error> {
        self.seen.push(Event::Format(generation, format));
        Ok(())
    }
    fn present(&mut self, frame: &Frame) -> Result<Status, Self::Error> {
        if self.stalled.get() {
            return Ok(Status::Stalled);
        }
        self.seen.push(Event::Pixel(
            frame.generation,
            frame.data[..4].try_into().unwrap(),
        ));
        Ok(Status::Accepted)
    }
    fn set_paused(&mut self, _: bool) -> Result<(), Self::Error> {
        if self.fail.get() {
            Err("pause")
        } else {
            Ok(())
        }
    }
    fn reset(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn stop(&mut self) -> Result<(), Self::Error> {
        self.seen.push(Event::Stop);
        Ok(())
    }
}

#[test]
fn stalled_head_format_order_pause_reset_and_disconnect() {
    let mut video = Video::new(Probe::default(), LIMITS).unwrap();
    let wide = Format {
        width: 2,
        height: 1,
    };
    video.push(part(0, 0, &[1; 4])).unwrap();
    video
        .push(Fragment {
            format: wide,
            ..part(1, 0, &[2; 8])
        })
        .unwrap();
    video.set_paused(true).unwrap();
    assert_eq!(video.pump(), Ok(Progress::Idle));
    video.set_paused(false).unwrap();
    video.sink().stalled.set(true);
    for _ in 0..10 {
        assert_eq!(video.pump(), Ok(Progress::Stalled));
        assert_eq!(video.queued(), LIMITS);
    }
    video.sink().stalled.set(false);
    video.pump().unwrap();
    video.pump().unwrap();
    video.push(part(2, 0, &[3; 4])).unwrap();
    video.push(part(3, 0, &[3])).unwrap();
    video.reset().unwrap();
    assert_eq!(video.queued(), Limits::default());
    video
        .push(Fragment {
            generation: 1,
            format: wide,
            ..part(0, 0, &[4; 8])
        })
        .unwrap();
    assert_eq!(video.push(part(3, 1, &[3; 3])), Err(Error::Late));
    video.pump().unwrap();
    video.close().unwrap();
    video.close().unwrap();
    assert_eq!(video.push(part(8, 0, &[0; 4])), Err(Error::Closed));
    assert_eq!(
        video.sink().seen,
        [
            Event::Format(0, PIXEL),
            Event::Pixel(0, [1; 4]),
            Event::Format(0, wide),
            Event::Pixel(0, [2; 4]),
            Event::Format(1, wide),
            Event::Pixel(1, [4; 4]),
            Event::Stop
        ]
    );
}

#[test]
fn failed_command_stops_even_when_full() {
    let mut video = Video::new(Probe::default(), LIMITS).unwrap();
    for n in 0..2 {
        video.push(part(n, 0, &[0; 4])).unwrap();
    }
    video.sink().fail.set(true);
    assert_eq!(video.set_paused(true), Err(Error::Sink("pause")));
    assert_eq!(video.queued(), Limits::default());
    assert_eq!(video.pump(), Err(Error::Closed));
    video.close().unwrap();
    assert_eq!(video.sink().seen, [Event::Stop]);
}

#[test]
fn stale_fragments_cannot_disrupt_reassembly_or_rewind_pts() {
    let mut video = Video::new(NullVideo::default(), LIMITS).unwrap();
    let dependent = |sequence| Fragment {
        sync: false,
        ..part(sequence, 0, &[1; 4])
    };
    assert_eq!(video.push(dependent(0)), Err(Error::NeedSync));
    video.push(part(1, 0, &[1; 4])).unwrap();
    video.push(part(2, 0, &[2])).unwrap();
    assert_eq!(video.push(part(1, 0, &[1; 4])), Err(Error::Late));
    assert_eq!(
        video.push(Fragment {
            generation: 1,
            ..part(2, 1, &[8; 3])
        }),
        Err(Error::Late)
    );
    video.push(part(2, 1, &[2; 3])).unwrap();
    video.pump().unwrap();
    video.pump().unwrap();
    assert_eq!(
        video.push(Fragment {
            pts: Duration::ZERO,
            ..dependent(3)
        }),
        Err(Error::Late)
    );
    assert_eq!(video.push(dependent(4)), Err(Error::NeedSync));
    video.push(part(5, 0, &[5; 4])).unwrap();
    let wide = Format {
        width: 2,
        height: 1,
    };
    assert_eq!(
        video.push(Fragment {
            format: wide,
            ..dependent(6)
        }),
        Err(Error::NeedSync)
    );
    video
        .push(Fragment {
            format: wide,
            ..part(7, 0, &[7; 8])
        })
        .unwrap();
    assert_eq!(video.late_drops(), 3);
    assert_eq!(video.pump(), Ok(Progress::Presented));
    assert_eq!(video.pump(), Ok(Progress::Presented));
    assert_eq!(video.sink().formats, 2);
    assert_eq!(video.sink().last_pts, Some(Duration::from_millis(7)));
}

#[test]
fn opens_the_selected_factories_or_releases_both_branches() {
    use openplayd::output::video::renderer::*;
    use std::rc::Rc;
    struct Fake {
        live: Rc<()>,
        missing: Option<Stage>,
        actual: Negotiated,
    }
    impl Registry for Fake {
        type Handle = (Rc<()>, &'static str);
        fn open(&mut self, stage: Stage, name: &'static str) -> Option<Self::Handle> {
            (self.missing != Some(stage)).then(|| (self.live.clone(), name))
        }
        fn negotiate(&mut self, _: &mut [Self::Handle], _: Color) -> Result<Negotiated, Stage> {
            Ok(self.actual)
        }
    }
    let mut backend = Fake {
        live: Rc::new(()),
        missing: None,
        actual: Negotiated {
            decoder: Decoder::Software,
            format: PixelFormat::Yuv420p,
            full_rgb: false,
            bt709: false,
        },
    };
    let color = Color::default();
    let auto = Factories::default();
    for missing in [
        Stage::Parser,
        Stage::Decoder,
        Stage::Converter,
        Stage::VideoSink,
        Stage::AudioSink,
    ] {
        backend.missing = Some(missing);
        assert_eq!(auto.start(&mut backend, color).err(), Some(missing));
        assert_eq!(Rc::strong_count(&backend.live), 1);
    }
    backend.missing = None;
    for (decoder, name) in [
        (Decoder::Automatic, "decodebin"),
        (Decoder::Software, "avdec_h264"),
        (Decoder::V4l2, "v4l2h264dec"),
        (Decoder::VideoToolbox, "vtdec_hw"),
    ] {
        if decoder != Decoder::Automatic {
            backend.actual.decoder = decoder;
        }
        let plan = Factories { decoder, ..auto };
        let pipeline = plan.start(&mut backend, color).unwrap();
        assert_eq!(pipeline.handles[1].1, name);
        assert_eq!(
            pipeline.handles[2].1,
            if decoder == Decoder::V4l2 {
                "v4l2convert"
            } else {
                "videoconvert"
            }
        );
        assert_eq!(pipeline.actual.decoder, backend.actual.decoder);
    }
    let software = Factories {
        decoder: Decoder::Software,
        ..auto
    };
    assert_eq!(
        software.start(&mut backend, color).err(),
        Some(Stage::Decoder)
    );
    assert_eq!(
        auto.start(
            &mut backend,
            Color {
                rgb: Rgb::Full,
                ..color
            }
        )
        .err(),
        Some(Stage::Converter)
    );
    assert_eq!(Rc::strong_count(&backend.live), 1);
}

#[test]
fn profile_counts_are_per_session_and_never_derived_from_sender_reports() {
    use openplayd::output::video::{
        Capabilities, Error, Profile, Route,
        stats::{Counts, Delivery, Frames},
    };
    let mut target = Profile::DIRECT.target();
    target.fullscreen = true;
    target.sender_reports = true;
    target.overscan = true;
    target.fps = 24;
    let mut display = Capabilities::PLAYER;
    display.fullscreen = false;
    assert_eq!(target.resolve(Route::Mirror, display), Err(Error::Display));
    display.fullscreen = true;
    display.display = Some(2);
    assert_eq!(target.resolve(Route::Mirror, display), Err(Error::Display));
    target.display = Some(2);
    let profile = target.resolve(Route::Mirror, display).unwrap();
    let mut frames = Frames::new(profile);
    for n in 0..48 {
        let at = Duration::from_secs_f64(f64::from(n) / 24.0);
        frames.record(
            at,
            if n % 16 == 0 {
                Delivery::Dropped
            } else {
                Delivery::Presented
            },
        );
    }
    let local = frames.report();
    assert_eq!(
        local.local,
        Counts {
            received: 48,
            submitted: 45,
            presented: 45,
            dropped: 3
        }
    );
    assert!((local.observed_fps.unwrap() - 24.0).abs() < 0.001);
    assert_eq!(local.sender_fps, None);
    frames.sender(24.0);
    for bad in [-0.1, f64::NAN, 256.0] {
        frames.sender(bad);
    }
    assert_eq!(frames.report().local, local.local);
    assert_eq!(frames.report().sender_reports, 1);
    assert_eq!(frames.report().sender_fps, Some(24.0));
    assert_eq!(Frames::new(profile).report().local, Counts::default());
    let mut disabled = Frames::new(Profile::MIRROR);
    disabled.sender(24.0);
    assert_eq!(disabled.report().sender_reports, 0);
}

#[test]
fn high_refresh_is_not_implied_by_a_higher_ceiling() {
    use openplayd::output::video::{Capabilities, Error, Profile, Route};
    let mut request = Profile::MIRROR.target();
    request.refresh_hz = 144;
    let mut caps = Capabilities::PLAYER;
    caps.refresh_hz = 240;
    assert_eq!(request.resolve(Route::Mirror, caps), Err(Error::Display));
    caps.refresh_hz = 144;
    assert_eq!(
        request.resolve(Route::Mirror, caps).unwrap().target(),
        request
    );
}

#[test]
fn high_refresh_selects_only_listed_rates_without_raising_throughput() {
    use openplayd::output::video::{Capabilities, Error, Profile, Route};
    let mut caps = Capabilities {
        refresh_hz: 240,
        display: Some(1),
        ..Capabilities::PLAYER
    };
    let mut request = Profile::DIRECT.target();
    request.display = caps.display;
    for (hz, modes, selected) in [
        (240, &[120, 240, 144, 60][..], 240),
        (240, &[60, 144, 120], 144),
        (240, &[60, 120], 120),
        (144, &[240, 144], 144),
        (144, &[120, 240], 120),
        (144, &[240, 60], 60),
        (120, &[60], 60),
    ] {
        request.refresh_hz = hz;
        for route in [Route::Mirror, Route::Direct] {
            let profile = request.resolve_display(route, caps, modes).unwrap();
            assert_eq!(profile.target(), request);
            assert_eq!(profile.selected_hz(), selected);
            #[cfg(feature = "direct")]
            if route == Route::Direct {
                assert_eq!(profile.picture().unwrap().rate, 30);
            }
        }
    }
    request.refresh_hz = 240;
    for modes in [&[][..], &[90], &[0, 60], &[60, 241], &[60; 256]] {
        assert!(request.resolve_display(Route::Direct, caps, modes).is_err());
    }
    let resolve = |request: openplayd::output::video::Request, caps| {
        request.resolve_display(Route::Direct, caps, &[120, 60])
    };
    request.refresh_hz = 256;
    assert_eq!(resolve(request, caps), Err(Error::Rate));
    request.refresh_hz = 240;
    for fps in [0, 3, 31, 60, 144, 240] {
        request.fps = fps;
        assert_eq!(resolve(request, caps), Err(Error::Rate));
    }
    caps.max_fps = 240;
    assert_eq!(resolve(request, caps), Err(Error::Rate));
    request.fps = 60;
    assert_eq!(resolve(request, caps).unwrap().target().fps, 60);
    caps.frame_bytes = 1;
    assert_eq!(resolve(request, caps), Err(Error::Memory));
    request.display = None;
    assert_eq!(resolve(request, caps), Err(Error::Display));
}

#[test]
fn high_refresh_readback_requires_current_backend_evidence() {
    use openplayd::output::video::{
        Capabilities, Error, Profile, Refresh, Route,
        stats::{Delivery, Frames},
    };
    let mut target = Profile::MIRROR.target();
    target.refresh_hz = 240;
    target.fps = 24;
    target.sender_reports = true;
    target.display = Some(2);
    let caps = Capabilities {
        refresh_hz: 240,
        display: target.display,
        ..Capabilities::PLAYER
    };
    let modes = &[60, 120, 240];
    let profile = target.resolve_display(Route::Mirror, caps, modes).unwrap();
    let mut frames = Frames::new(profile);
    frames.sender(30.0);
    frames.record(Duration::ZERO, Delivery::Submitted);
    frames.record(Duration::from_millis(50), Delivery::Presented);
    let start = frames.report();
    assert_eq!(start.observed_fps, Some(20.0));
    assert_eq!(start.sender_fps, Some(30.0));
    assert_eq!(start.input_fps, None);
    assert_eq!(start.decoder, None);
    assert_eq!(start.local.presented, 1);
    let status = |selected_hz, confirmed_hz| Refresh {
        configured_hz: 240,
        selected_hz,
        confirmed_hz,
    };
    assert_eq!(start.refresh, status(Some(240), None));
    frames.update_display(caps, modes, Some(120)).unwrap();
    assert_eq!(frames.report().refresh, status(Some(240), Some(120)));
    let fallback = frames.update_display(caps, &[60, 120], Some(60)).unwrap();
    assert_eq!(fallback.selected_hz(), 120);
    assert_eq!(fallback.target(), target);
    assert_eq!(frames.report().refresh, status(Some(120), Some(60)));
    frames.disconnect_display();
    assert_eq!(frames.report().refresh, status(None, None));
    let wrong = Capabilities {
        display: Some(1),
        ..caps
    };
    assert_eq!(
        frames.update_display(wrong, modes, Some(240)),
        Err(Error::Display)
    );
    assert_eq!(frames.report().refresh, status(None, None));
    frames.update_display(caps, &[60], None).unwrap();
    assert_eq!(frames.report().refresh, status(Some(60), None));
    frames.update_display(caps, modes, Some(240)).unwrap();
    assert_eq!(frames.report().refresh, status(Some(240), Some(240)));
    assert_eq!(
        frames.update_display(caps, modes, Some(144)),
        Err(Error::Display)
    );
    assert_eq!(frames.report().refresh.confirmed_hz, None);
    assert_eq!(frames.report().local, start.local);
    assert_eq!(frames.report().sender_fps, start.sender_fps);
    assert_eq!(frames.report().observed_fps, start.observed_fps);
    assert_eq!(Frames::new(profile).report().refresh, start.refresh);
}

#[test]
fn targets_are_route_local_and_checked_before_use() {
    use openplayd::output::video::{Capabilities, Error, Profile, Route};
    let mut request = Profile::MIRROR.target();
    let direct = Profile::DIRECT.target();
    assert_eq!((direct.width, direct.height, direct.fps), (1280, 720, 30));
    assert_eq!(
        (request.width, request.height, request.fps),
        (1920, 1080, 30)
    );
    let mut caps = Capabilities::PLAYER;
    request.fps = 60;
    assert_eq!(request.resolve(Route::Mirror, caps), Err(Error::Rate));
    caps.max_fps = 60;
    let fast = request.resolve(Route::Mirror, caps).unwrap();
    #[cfg(feature = "direct")]
    {
        assert_eq!(fast.picture(), Err(Error::Route));
        let picture = request
            .resolve(Route::Direct, caps)
            .unwrap()
            .picture()
            .unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.rate),
            (1920, 1080, 60)
        );
    }
    caps.frame_bytes -= 1;
    assert_eq!(request.resolve(Route::Mirror, caps), Err(Error::Memory));
    request.overscan = true;
    assert_eq!(request.resolve(Route::Direct, caps), Err(Error::Route));
    for width in [0, 1919, 3840, u32::MAX] {
        request.width = width;
        assert_eq!(request.resolve(Route::Mirror, caps), Err(Error::Dimensions));
    }
    assert_eq!(fast.target().fps, 60);
    assert_eq!(fast.target().width, 1920);
}
