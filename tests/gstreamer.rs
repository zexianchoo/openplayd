//! Native, headless video integration. No device selection, audio or networking.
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
