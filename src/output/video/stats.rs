//! One bounded accumulator per stream. Writes to an external player count as
//! submissions, not confirmed physical presentations.
use super::{
    Capabilities, Error, Profile, Refresh,
    renderer::{Decoder, PixelFormat},
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Dropped,
    Submitted,
    /// Only for a sink with synchronous presentation acknowledgement.
    Presented,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub received: u64,
    /// Includes acknowledged presentations.
    pub submitted: u64,
    pub presented: u64,
    pub dropped: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    /// Stream startup profile. See `refresh` for the current display state.
    pub profile: Profile,
    pub refresh: Refresh,
    pub local: Counts,
    /// Local ingress for mirror or decoded picture deliveries for direct.
    /// Not the stream metadata or the physical display cadence.
    pub observed_fps: Option<f64>,
    /// Declared source rate from the input demuxer, not the output target.
    pub input_fps: Option<f64>,
    pub codec: Option<Codec>,
    pub sender_fps: Option<f64>,
    pub sender_reports: u64,
    pub decoder: Option<Decoder>,
    pub decoded: Option<(PixelFormat, u32, u32)>,
}

pub struct Frames {
    report: Report,
    first: Option<Duration>,
}

impl Frames {
    pub fn new(profile: Profile) -> Self {
        Self {
            first: None,
            report: Report {
                profile,
                refresh: profile.refresh(),
                local: Counts::default(),
                observed_fps: None,
                input_fps: None,
                codec: None,
                sender_fps: None,
                sender_reports: 0,
                decoder: None,
                decoded: None,
            },
        }
    }

    pub fn report(&self) -> Report {
        self.report
    }

    /// Supply a fresh snapshot from the selected display backend, never
    /// sender data. `active_hz` is optional even when modes are known. The
    /// returned selection is for subsequent negotiation, not a mode switch.
    pub fn update_display(
        &mut self,
        caps: Capabilities,
        supported_hz: &[u16],
        active_hz: Option<u16>,
    ) -> Result<Profile, Error> {
        // Never carry confirmation across a failed or incomplete refresh.
        self.disconnect_display();
        let start = self.report.profile;
        let selected = start
            .target()
            .resolve_display(start.route(), caps, supported_hz)?;
        if active_hz.is_some_and(|hz| !supported_hz.contains(&hz)) {
            return Err(Error::Display);
        }
        self.report.refresh = Refresh {
            confirmed_hz: active_hz,
            ..selected.refresh()
        };
        Ok(selected)
    }

    /// Forget the selection and its readback, not the original preference
    /// or any frame statistics. Reconnection requires a fresh snapshot.
    pub fn disconnect_display(&mut self) {
        self.report.refresh.selected_hz = None;
        self.report.refresh.confirmed_hz = None;
    }

    pub fn record(&mut self, at: Duration, delivery: Delivery) {
        let counts = &mut self.report.local;
        counts.received = counts.received.saturating_add(1);
        if delivery == Delivery::Dropped {
            counts.dropped = counts.dropped.saturating_add(1);
        } else {
            counts.submitted = counts.submitted.saturating_add(1);
            if delivery == Delivery::Presented {
                counts.presented = counts.presented.saturating_add(1);
            }
        }
        let elapsed = at.saturating_sub(*self.first.get_or_insert(at));
        if !elapsed.is_zero() {
            self.report.observed_fps = Some((counts.received - 1) as f64 / elapsed.as_secs_f64());
        }
    }

    /// Call only on receipt of an actual decoded frame. Never infer the
    /// automatic decoder's identity from the requested profile.
    pub fn decoded(
        &mut self,
        format: PixelFormat,
        width: u32,
        height: u32,
        decoder: Option<Decoder>,
    ) {
        self.report.decoded = Some((format, width, height));
        self.report.decoder = decoder.filter(|d| *d != Decoder::Automatic);
    }

    /// Independent of local frame counts. Unavailable is not zero fps.
    pub fn sender(&mut self, fps: f64) {
        if self.report.profile.target().sender_reports && (0.0..=255.0).contains(&fps) {
            self.report.sender_fps = Some(fps);
            self.report.sender_reports = self.report.sender_reports.saturating_add(1);
        }
    }
}

#[cfg(all(feature = "mirroring", feature = "discovery"))]
pub(crate) mod session {
    use super::*;
    use std::{
        sync::{Arc, Mutex, OnceLock, PoisonError},
        time::Instant,
    };
    pub(crate) type Observer = Arc<OnceLock<Box<dyn Fn(Report) + Send + Sync>>>;

    /// Shared only by the video worker and its control session. No callback
    /// runs on a frame or under a lock. The last owner emits one summary.
    pub(crate) struct Meter {
        observer: Observer,
        metrics: Option<crate::telemetry::Metrics>,
        frames: Mutex<Frames>,
        start: Instant,
    }
    impl Meter {
        pub fn new(profile: Profile, observer: Observer) -> Self {
            Self {
                observer,
                metrics: None,
                frames: Mutex::new(Frames::new(profile)),
                start: Instant::now(),
            }
        }
        pub fn with_metrics(mut self, metrics: Option<crate::telemetry::Metrics>) -> Self {
            self.metrics = metrics;
            self
        }
        pub fn record(&self, outcome: Delivery) {
            if let Some(metrics) = &self.metrics {
                metrics.video(outcome);
            }
            let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
            frames.report.codec = Some(Codec::H264);
            frames.record(self.start.elapsed(), outcome);
        }
        #[cfg(feature = "direct")]
        pub fn source(&self, codec: Option<Codec>, millifps: Option<u32>) {
            let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
            frames.report.codec = codec;
            frames.report.input_fps = millifps.map(|fps| f64::from(fps) / 1000.0);
        }
        #[cfg(feature = "direct")]
        pub fn picture(&self, picture: crate::direct::Picture, decoder: Decoder) {
            let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
            frames.decoded(
                PixelFormat::Yuv420p,
                picture.width,
                picture.height,
                Some(decoder),
            );
            frames.record(self.start.elapsed(), Delivery::Submitted);
        }
        pub fn feedback(&self, bytes: &[u8]) {
            if bytes.is_empty() || bytes.len() > 512 {
                return;
            }
            let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
            if !frames.report.profile.target().sender_reports {
                return;
            }
            let Some(dict) = crate::mirror::plist::dictionary(bytes) else {
                return;
            };
            if let Some(value) = dict.get("fps")
                && let Some(fps) = value
                    .as_real()
                    .or_else(|| value.as_unsigned_integer().map(|v| v as f64))
            {
                frames.sender(fps);
            }
        }
    }
    impl Drop for Meter {
        fn drop(&mut self) {
            if let Some(observe) = self.observer.get() {
                observe(
                    self.frames
                        .get_mut()
                        .unwrap_or_else(PoisonError::into_inner)
                        .report(),
                );
            }
        }
    }
}
