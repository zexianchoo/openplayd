[Issue #6](https://github.com/zexianchoo/openplayd/issues/6) · [Parent M5](../migrate-uxplay-to-rust/tasks.md#6-m5-video-and-output) · [T5](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Evidence and blockers](evidence.md)

## 6.1 Video reassembly

- [x] 6.1.1 Write failing [clear-video contracts](specs/video-reassembly/spec.md), then own and reassemble ordered RGBA fragments under count and byte limits.
- [x] 6.1.2 Verify format-before-frame, loss, pause, reset, stale rejection and recovery with `cargo test --locked --test video`.

## 6.2 Renderer validation

- [x] 6.2.1 Exercise null output, simulated markers and impaired replay with `cargo test --locked --test t5 -- --nocapture` and the video contracts.
- [x] 6.2.2 Review optional licenses and exercise the [native sink contract](specs/renderer-validation/spec.md) with `cargo test --locked --features gstreamer --test gstreamer -- --nocapture`.
- [x] 6.2.3 Run complete default and optional checks, stage new paths, validate the map and all OpenSpec changes. [Local checks](evidence.md#local-checks) passed.
- [x] 6.2.4 Integrate [#5](https://github.com/zexianchoo/openplayd/issues/5) clock and audio sink contracts in the shared `media::av::Av` owner. Verify coordinated generations, pause, flush and cleanup in `cargo test --locked --test av`.
- [x] 6.2.4a Bind the shared owner to the authorized session lifecycle and verify session-level teardown in `cargo test --locked --test av session_requires_a_grant_and_closes_on_expiry` (denial, pause, flush, stale generation, expiry and idempotent teardown).
- [x] 6.2.5 Collect [paired native headless A/V timing](evidence.md#real-time-headless-qualification), null output, impairment and teardown evidence.
- [ ] 6.2.6 Record physical output and pinned reference comparisons separately before claiming device support.

## 6.3 Native audio output

- [x] 6.3.1 Implement [bounded native PCM output](specs/native-audio-output/spec.md) alongside video, preserving M4 synchronous sinks.
- [x] 6.3.2 Verify paired session control, timing, stalls and terminal cleanup with `cargo test --locked --features gstreamer --test gstreamer`. [Headless evidence](evidence.md#63-native-pcm-output).
