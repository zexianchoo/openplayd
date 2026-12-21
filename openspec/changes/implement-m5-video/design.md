## Context

[Issue #6](https://github.com/zexianchoo/openplayd/issues/6) · [Parent tasks 6.1 and 6.2](../migrate-uxplay-to-rust/tasks.md#6-m5-video-and-output) · [T5](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Evidence](evidence.md)

## Goals / Non-Goals

Exercise clear A/V queues and native output through a synthetic authorized session without a sender or device. No decoder, protected inputs, new wire format, playback advertisement or RTSP dispatch changes.

## Decisions

### 6.1 One ordered queue per video owner

`media::video::Video` accepts borrowed `Fragment`s containing generation, sequence, relative `Duration`, sync flag, dimensions, offset and bytes. The only representation is packed RGBA8. An explicit synthetic sync flag models decodable boundaries without assuming a codec or inventing a wire format. The caller supplies nonwrapping sequence numbers and nondecreasing PTS within a generation.

`media::mirror` validates a start before reserving the entire payload, including partial frames in both budgets. A new sequence abandons any incomplete predecessor. Reject an incoming frame at capacity instead of evicting accepted data. A non-sync frame requires an immediately preceding complete frame of the same format. Announce format on dequeue so a new dimension cannot affect already queued pixels. Pump once per caller decision. Reset invalidates the generation and timing after the sink acknowledges its flush.

### 6.2 Explicit output selection

`output::VideoSink` distinguishes acceptance from backpressure. Retain the stalled head without repeating its format event. Pause, reset and stop bypass queue capacity. Errors stop admission and attempt shutdown once, preserving a simultaneous stop error. Drop is a fallback. `NullVideo` stores counters, not pixels. The deterministic T5 probe records simulated acceptance offsets separately from native checks.

The nondefault `gstreamer` feature uses a single producer and `appsrc ! videoconvert` with a trusted caller-supplied sink. Initialize GStreamer first and supply a bounded sink which acknowledges state changes without preroll (`async=false`). The Rust and appsrc queues each have explicit independent count and byte budgets. The adapter checks appsrc levels before nonblocking writes. It polls bus errors even on idle pumps, checks state transitions and resets via NULL to discard in-flight data. No pipeline strings or device names come from input. The caller must keep pumping for asynchronous errors. An accepted buffer does not prove physical presentation.

### 6.3 Native PCM in the paired owner

Construct `GstAudio::new(output, config, channels)` alongside `GstVideo` in `Receiver::start` after authorization. The PCM sink must accept interleaved S16LE mono or stereo at the configured RTP clock rate. Reject partial sample frames, invalid channel counts and a rate inconsistent with the paired owner. Buffer PTS uses the M4 generation-relative playout time. Duration uses the number of complete sample frames, not the interval between packets.

`AudioOutput<E>` shares the video backend's error type. Synchronous `AudioSink` implementations consume immediately via a blanket implementation. `GstAudio` instead returns the original frame if the next nonblocking write cannot fit. `Av` restores that frame to the front within the same queue budget and exposes `Step::audio_stalled` separately from acceptance and idle. The audio and video pipelines share the appsrc implementation, not a downstream queue. Owner-paced sources avoid asynchronous live-source unlocking during rapid pause and resume.

The owner polls both buses even while paused. It acknowledges controls only after both sinks succeed, stops both on failure and reports simultaneous faults. Reset clears downstream queues through NULL before the next generation. The receiver restores a paused session's state before admitting new media.

### Provenance and dependency review

[Source map](../migrate-uxplay-to-rust/design.md#source-map-and-order), UxPlay v1.73.7 `df67c212a433cf6dda3676dd40c097900d24e645`: `lib/raop_rtp_mirror.c` and `lib/mirror_buffer.c` map to `src/media/{mirror,video}.rs`, `renderers/video_renderer.c` and `renderers/audio_renderer.c` map to `src/output/`. Responsibility mapping only. New Rust and synthetic tests are original GPL-3.0-only work, no upstream code or assets adapted. Native PCM adds no dependency or plugin beyond the existing appsrc binding.

`cargo metadata --locked --features gstreamer --format-version=1` identifies gstreamer-app 0.25.2 and gstreamer 0.25.4 (MIT OR Apache-2.0) and MIT sys bindings. Other locked licenses offer MIT or Apache-2.0, including LLVM exception and Unicode-3.0 notice obligations where applicable. `gst-inspect-1.0` reports LGPL for appsrc, appsink and videoconvert here. No native libraries distributed. Review the actual sink, plugins and notices before packaging.

## Risks / Trade-offs

The adapter's state acknowledgment wait is bounded to 500 ms, not a guarantee against arbitrary native plugins blocking inside a call. A test appsink cannot certify display latency or real A/V scheduling. No native device is selected or certified.

## Migration Plan

Use the authorized library APIs and [checks](tasks.md). Rerun integrated T5 before enabling any playback capability. Roll back native output by omitting the feature. The default listener does not use either path.
