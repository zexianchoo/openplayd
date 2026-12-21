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
