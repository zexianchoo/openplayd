//! Receiver-local aggregate counters. Create one [`Metrics`] per receiver and
//! pass a clone to [`crate::receiver::Receiver::with_metrics`]. Only the reader
//! formats text. No peer, request, device or media identifiers are collected.
pub mod http;

use std::{
    fmt::Write,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};

/// Clones share the counters and their monotonic time origin.
#[derive(Clone)]
pub struct Metrics {
    origin: Instant,
    counters: Arc<Counters>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            counters: Arc::default(),
        }
    }
}

#[derive(Default)]
struct Counters {
    connections: AtomicU64,
    active: AtomicU64,
    rejections: AtomicU64,
    successes: AtomicU64,
    failures: AtomicU64,
    mirror: Sessions,
    direct: Sessions,
    music: Sessions,
    submitted: AtomicU64,
    dropped: AtomicU64,
    samples: AtomicU64,
}

#[derive(Default)]
struct Sessions {
    starts: AtomicU64,
    ends: AtomicU64,
}

impl Sessions {
    fn snapshot(&self) -> Media {
        let ends_total = self.ends.load(Relaxed);
        let starts_total = self.starts.load(Relaxed);
        Media {
            starts_total,
            ends_total,
            active: starts_total.saturating_sub(ends_total),
        }
    }
}

/// A count of media lifetimes on one route, not a count of tracks or requests.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Media {
    pub active: u64,
    pub starts_total: u64,
    pub ends_total: u64,
}

/// Independent atomic readings. A running worker may advance between fields.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Snapshot {
    pub connections_total: u64,
    pub active_connections: u64,
    pub rejections_total: u64,
    pub pairing_success_total: u64,
    pub pairing_failure_total: u64,
    pub mirror: Media,
    pub direct: Media,
    pub music: Media,
    pub video_frames_submitted_total: u64,
    pub video_frames_dropped_total: u64,
    /// Individual interleaved 16-bit samples in successful PCM output blocks.
    pub audio_output_samples_total: u64,
    /// Whole seconds since the handle was created.
    pub uptime_seconds: u64,
}

impl Metrics {
    /// Read the aggregates without resetting them or waiting for workers.
    pub fn snapshot(&self) -> Snapshot {
        let c = &self.counters;
        Snapshot {
            connections_total: c.connections.load(Relaxed),
            active_connections: c.active.load(Relaxed),
            rejections_total: c.rejections.load(Relaxed),
            pairing_success_total: c.successes.load(Relaxed),
            pairing_failure_total: c.failures.load(Relaxed),
            mirror: c.mirror.snapshot(),
            direct: c.direct.snapshot(),
            music: c.music.snapshot(),
            video_frames_submitted_total: c.submitted.load(Relaxed),
            video_frames_dropped_total: c.dropped.load(Relaxed),
            audio_output_samples_total: c.samples.load(Relaxed),
            uptime_seconds: self.origin.elapsed().as_secs(),
        }
    }

    /// Prometheus text format 0.0.4, including zeroes for inactive routes.
    pub fn prometheus(&self) -> String {
        let s = self.snapshot();
        let mut out = String::with_capacity(2500);
        let mut family = |name: &str, kind: &str, help: &str, samples: &[(&str, u64)]| {
            // Writing to String is infallible. Label sets are fixed literals.
            let _ = writeln!(out, "# HELP openplayd_{name} {help}");
            let _ = writeln!(out, "# TYPE openplayd_{name} {kind}");
            for (labels, value) in samples {
                let _ = writeln!(out, "openplayd_{name}{labels} {value}");
            }
        };
        let routes = |field: fn(Media) -> u64| {
            [
                ("{route=\"mirror\"}", field(s.mirror)),
                ("{route=\"direct\"}", field(s.direct)),
                ("{route=\"music\"}", field(s.music)),
            ]
        };
        family(
            "connections_total",
            "counter",
            "Admitted control connections.",
            &[("", s.connections_total)],
        );
        family(
            "active_connections",
            "gauge",
            "Active control connections.",
            &[("", s.active_connections)],
        );
        family(
            "rejections_total",
            "counter",
            "Connections refused at capacity.",
            &[("", s.rejections_total)],
        );
        family(
            "pairing_total",
            "counter",
            "Concluded native pairing attempts.",
            &[
                ("{outcome=\"success\"}", s.pairing_success_total),
                ("{outcome=\"failure\"}", s.pairing_failure_total),
            ],
        );
        family(
            "active_media_sessions",
            "gauge",
            "Active media sessions.",
            &routes(|m| m.active),
        );
        family(
            "media_starts_total",
            "counter",
            "Media sessions started.",
            &routes(|m| m.starts_total),
        );
        family(
            "media_ends_total",
            "counter",
            "Media sessions ended.",
            &routes(|m| m.ends_total),
        );
        family(
            "video_frames_submitted_total",
            "counter",
            "Video frames submitted to output, not confirmed presentations.",
            &[("", s.video_frames_submitted_total)],
        );
        family(
            "video_frames_dropped_total",
            "counter",
            "Video frames dropped before successful output.",
            &[("", s.video_frames_dropped_total)],
        );
        family(
            "audio_output_samples_total",
            "counter",
            "Individual PCM channel samples submitted to output.",
            &[("", s.audio_output_samples_total)],
        );
        family(
            "uptime_seconds",
            "gauge",
            "Seconds since metrics creation.",
            &[("", s.uptime_seconds)],
        );
        out
    }

    pub(crate) fn connected(&self) -> Connection {
        self.counters.connections.fetch_add(1, Relaxed);
        self.counters.active.fetch_add(1, Relaxed);
        Connection(self.counters.clone())
    }

    pub(crate) fn rejected(&self) {
        self.counters.rejections.fetch_add(1, Relaxed);
    }
}

pub(crate) struct Connection(Arc<Counters>);

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Relaxed);
    }
}

#[cfg(all(feature = "discovery", feature = "pairing"))]
mod pairing {
    use super::*;

    pub(crate) struct Attempt<'a> {
        counters: &'a Counters,
        verified: bool,
    }

    impl Metrics {
        pub(crate) fn pairing(&self) -> Attempt<'_> {
            Attempt {
                counters: &self.counters,
                verified: false,
            }
        }
    }

    impl Attempt<'_> {
        pub(crate) fn verified(mut self) {
            self.verified = true;
        }
    }

    impl Drop for Attempt<'_> {
        fn drop(&mut self) {
            let outcome = if self.verified {
                &self.counters.successes
            } else {
                &self.counters.failures
            };
            outcome.fetch_add(1, Relaxed);
        }
    }
}

#[cfg(all(feature = "discovery", feature = "mirroring"))]
pub(crate) use media::MediaSession;

#[cfg(all(feature = "discovery", feature = "mirroring"))]
mod media {
    use super::*;
    use crate::{output::video::stats::Delivery, session::ownership::Route};

    /// Owned by one clip or stream group, never a socket or an individual request.
    pub(crate) struct MediaSession {
        pub(crate) metrics: Metrics,
        route: Route,
        active: bool,
    }

    impl Metrics {
        pub(crate) fn media(&self, route: Route) -> MediaSession {
            let mut session = MediaSession {
                metrics: self.clone(),
                route,
                active: false,
            };
            session.set_active(true);
            session
        }

        pub(crate) fn video(&self, delivery: Delivery) {
            let count = match delivery {
                Delivery::Dropped => &self.counters.dropped,
                Delivery::Submitted | Delivery::Presented => &self.counters.submitted,
            };
            count.fetch_add(1, Relaxed);
        }

        pub(crate) fn pcm(&self, bytes: usize) {
            self.counters
                .samples
                .fetch_add((bytes / size_of::<i16>()) as u64, Relaxed);
        }
    }

    impl MediaSession {
        /// A direct clip can be retained after EOF and resumed by a seek.
        pub(crate) fn set_active(&mut self, active: bool) {
            if self.active == active {
                return;
            }
            self.active = active;
            let counters = &self.metrics.counters;
            let sessions = match self.route {
                Route::Direct => &counters.direct,
                Route::Mirror => &counters.mirror,
                Route::Music => &counters.music,
            };
            let count = if active {
                &sessions.starts
            } else {
                &sessions.ends
            };
            count.fetch_add(1, Relaxed);
        }
    }

    impl Drop for MediaSession {
        fn drop(&mut self) {
            self.set_active(false);
        }
    }
}

#[cfg(all(test, feature = "discovery", feature = "mirroring"))]
mod tests {
    use super::*;
    use crate::{
        output::video::{
            Profile,
            stats::{Delivery, session::Meter},
        },
        session::ownership::Route,
    };

    #[test]
    fn telemetry_mirror_meter_is_live_not_replayed_at_close() {
        let metrics = Metrics::default();
        let meter =
            Meter::new(Profile::MIRROR, Default::default()).with_metrics(Some(metrics.clone()));
        meter.record(Delivery::Dropped);
        meter.record(Delivery::Submitted);
        let s = metrics.snapshot();
        assert_eq!(
            (s.video_frames_submitted_total, s.video_frames_dropped_total),
            (1, 1)
        );
        drop(meter);
        assert_eq!(metrics.snapshot().video_frames_submitted_total, 1);
    }

    #[test]
    fn telemetry_session_ends_once_on_drop_or_explicit_end() {
        let metrics = Metrics::default();
        metrics.pairing().verified();
        let mirror = metrics.media(Route::Mirror);
        let mut clip = metrics.media(Route::Direct);
        assert_eq!(metrics.snapshot().pairing_success_total, 1);
        assert!(
            metrics
                .prometheus()
                .contains("openplayd_active_media_sessions{route=\"mirror\"} 1\n")
        );
        clip.set_active(true);
        clip.set_active(false);
        assert_eq!(metrics.snapshot().direct.active, 0);
        clip.set_active(true);
        drop(mirror);
        assert_eq!(metrics.snapshot().direct.active, 1);
        clip.set_active(false);
        drop(clip);
        let s = metrics.snapshot();
        assert_eq!(
            s.mirror,
            Media {
                active: 0,
                starts_total: 1,
                ends_total: 1
            }
        );
        assert_eq!(
            s.direct,
            Media {
                active: 0,
                starts_total: 2,
                ends_total: 2
            }
        );
        assert_eq!(s.music, Media::default());
    }
}
