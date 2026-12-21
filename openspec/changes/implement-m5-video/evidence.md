# M5 evidence: 2026-12-21, [issue #6](https://github.com/zexianchoo/openplayd/issues/6)

[Tasks](tasks.md) · [Parent M5](../migrate-uxplay-to-rust/tasks.md#6-m5-video-and-output) · [T5 measurement rules](../migrate-uxplay-to-rust/testing.md#measurement-and-device-runs)

macOS 27.3 arm64, stable rustc 1.100.1. Specification-only. No sender, network media or device. Original GPL-3.0-only Rust fixtures, no captures. Review pending.

## 6.1 Clear-video cases

`cargo test --locked --test video` initially failed to compile without media and output. Five tests passed in `9fee184`, then six with the stale-partial and format-change regression. Ordered splits, malformed metadata, exact-limit admission, overload, sync recovery, generation changes, pause and stop behaved as specified.

## 6.2 Synthetic replay

`cargo test --locked --test t5 -- --nocapture` (`9fee184`): both passed. The probe receives synthetic square-wave markers at ideal one-second ticks and color bars at 10 fps with a white flash every second. It observes virtual time at video acceptance, **not** audio playout. These offsets exercise the measurement code, not real synchronization. Ten seconds warm-up plus 1,800 simulated seconds. Occupancy checked after every push against 20 frames and 240 bytes.

| Case | Inputs | p95 absolute offset | Missed of 1,800 | Recovery and final state |
| --- | --- | --- | --- | --- |
| Clean | 16 ms injected delay | 16 ms | 0 | stopped, empty |
| Impaired | seed 42, 0–60 ms jitter, loss at frame 42 of each 100, blocked seconds [600,602) | 57 ms | 2 | 181 lost, 362 rejected until sync including warm-up, 20 queued discarded on reset, first sync at resume tick, stopped and empty |

## 6.2 Native headless

`cargo test --locked --features gstreamer --test gstreamer -- --nocapture` initially failed to compile without the adapter. With the local SDK and runtime library path set, five tests passed, including a stalled close in 304.583 µs in one run. Twenty-five additional runs of that target passed. GStreamer 1.28.10 `appsrc ! videoconvert ! appsink`, one-buffer appsink with clock sync disabled. Checked pixels, caps, PTS, pause/reset, stop to NULL under backpressure, synthetic bus failure, unrepresentable PTS and Drop. No sound or display. NULL is not a session worker or socket measurement.

## Local checks

Identify the source commit with `git log -1 --format=%H -- src/output/gstreamer.rs`. Fixture generator SHA-256 values (`shasum -a 256 tests/{video,t5,gstreamer}.rs`):

```text
07aaad91540c0eacf11d9f9f05c6e27eef109d1705a96414d6556d3b7b4e9847  tests/video.rs
aaea293762c7c8fb3547641143c2cb8e5a3eaeb7bd259ec59f228ea968af6c10  tests/t5.rs
f8fde67af93e0f7b994723814711d81bab698ea33b6f547674ef1045ab4a5470  tests/gstreamer.rs
```

- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`: passed, 15 tests. `cargo tree --locked` listed only openplayd.
- Optional SDK: conda-forge `gstreamer` and `gst-plugins-base` in ignored `target/gst`. The first native launch could not load libgstapp. For this macOS prefix, use the following command-scoped environment, not a system install:

```sh
export PKG_CONFIG_PATH="$PWD/target/gst/lib/pkgconfig"
export DYLD_FALLBACK_LIBRARY_PATH="$PWD/target/gst/lib"
export GST_PLUGIN_SYSTEM_PATH="$PWD/target/gst/lib/gstreamer-1.0"
export GST_REGISTRY="$PWD/target/gst-registry.bin"
cargo clippy --locked --features gstreamer --all-targets -- -D warnings
cargo test --locked --features gstreamer -- --nocapture
```

- Optional checks passed, 20 tests including the 5 native cases. Stalled close in this full run: 1.119667 ms.
- `python3 scripts/check_agents.py` after staging: 15 components. `openspec validate --all --strict --no-interactive`: initially rejected standalone verification sections and then overlong requirement text. Converted verification steps into scenarios, all four items passed.

## Blockers and unverified cases

- [#5](https://github.com/zexianchoo/openplayd/issues/5) is absent. Connect the shared clock, audio sink, generation and shutdown contracts after integration. Run the paired sink tests and count workers and sockets after stop. No integrated T5 pass or issue closure.
- Pinned UxPlay comparison not run. These are internal fixture APIs, not a sender-compatible receiver. No physical sender, display/audio device, Linux or Windows validation. No hardware, reference parity or playback claim.

## Integrated follow-up at `f3f08dd` (2026-12-21)

The combined tree now contains M4. The baseline `cargo test --locked --test audio --test video --test t5` passed 16 tests. The new `cargo test --locked --test av` initially failed with unresolved `media::av`. This follow-up tests the session-owner interface without modifying the session layer or connecting the listener.

### Shared owner and paired replay

On macOS 27.3 arm64 with stable Rust 1.100.1, `tests/av.rs` SHA-256 `dd4c770c237e35148ad6f94886e41865a270a647e3e4de871bdb8ff9436ee26d`:

- `cargo test --locked --test av -- --nocapture`: the M4 `NullSink` and M5 `NullVideo` consumed 1,810 paired PCM and RGBA markers. After ten warm-up ticks, 1,800 pairs, zero misses and p95 12 ms by shared virtual clock with a deliberate 12 ms video stall. Audio continued while video was stalled.
- `cargo test --locked --features gstreamer --test av -- --nocapture` with the local SDK environment above: 5 passed. M5 `GstVideo` and a test-only PCM appsrc fed separate bounded appsinks. Both callbacks checked bytes and paired PTS. After the same warm-up, 1,800 pairs, zero misses, p95 absolute host-monotonic callback difference 3.458 µs in this run. Close to both pipelines NULL took 115.375 µs. **Accelerated** one-second PTS ticks, sync disabled at both appsinks. This measures callback delivery, not wall-clock playback, physical synchronization or a production audio backend.
- Loss advanced at the 10 ms M4 deadline. A dependent video frame was rejected until the next sync. Saturation held at three packets / 12 bytes and two frames / 16 bytes. A separate 8-byte budget covered reordered and scheduled audio together. Pause held both streams, flush rejected both stale inputs and reanchored fresh media, and failed reset closed both outputs.
- `cargo fmt --check`, `cargo build --locked --bin openplayd`, strict all-target Clippy and the locked suites passed with 66 default and 72 GStreamer-enabled tests. `openspec validate --all --strict --no-interactive` passed 12 items. After staging, `python3 scripts/check_agents.py` reported only the missing `tests/av.rs` row. Coordinator owns the map and parent checklist.

### Integration handoff

Construct `media::av::Av` after authorization with one injected clock, both sinks and their limits. Capture `generation()` at ingress for `push_audio` and `push_video`. Supply generation-relative video PTS with zero corresponding to the first ordered audio timestamp. Serialize `poll` (including idle ticks), `set_paused`, `flush` and `close`. `flush` returns the new unpaused generation. Poll submits at most one due sample per stream. Audio writes must finish synchronously without retaining pending output. No worker, socket or device is created by this owner. Wiring it to session events, session resource counts, real-time paired scheduling, physical output and reference comparison remain unverified.

## 6.3 Native PCM output

2026-12-21, [#6](https://github.com/zexianchoo/openplayd/issues/6), base `3e7a82f`, macOS 27.3 arm64, stable Rust 1.100.1. GStreamer 1.28.10 from the local SDK environment above. Original synthetic fixtures in `tests/gstreamer.rs` (SHA-256 `a7afc9b1e2ed812b61509200ff1cb2051577044ec594b43d5f96d7d8ba0a04d9`). Identify the implementation with `git log -1 --format=%H -- src/output/gstreamer.rs` at this checkpoint.

- `cargo test --locked --features gstreamer --test gstreamer -- --nocapture`: five baseline video tests passed. The new receiver tests first failed to compile without `GstAudio`. The first integrated run exposed a flow error at immediate resume after paused flush. Local appsrc tracing showed a live source still flushing. Owner-paced non-live appsrc fixed the replay. All 11 tests passed, including 20 additional runs of the complete target.
- Through `Receiver` and `Av`, stereo S16LE at 8 kHz delivered exact bytes, two sample frames per 8-byte buffer, duration 250 µs, paired PTS 0 and 20 ms. After paused flush, both sinks were paused, stale audio was rejected and fresh media restarted at PTS zero. A retained stalled head was retried once in order. A separate mono case exhausted an 8-byte budget before the buffer-count limit, allowed video progress and closed both pipelines to NULL within two seconds.
- Invalid channel counts, rate mismatch, invalid limits and partial PCM samples were rejected. Audio bus failure during pause and simultaneous bus failures during a control command surfaced as typed errors and closed both streams. Explicit repeated stop and Drop reached NULL.
- `cargo fmt --check`, `cargo build --locked --bin openplayd` and `cargo clippy --locked --all-targets -- -D warnings` passed, including Clippy with `--features gstreamer`. `cargo test --locked`: 93 passed. `cargo test --locked --features gstreamer`: 105 passed, one ignored wall-clock soak. `tests/av.rs` unchanged.

These checks use caller-supplied headless appsinks only. PTS and duration are media timestamps, not measured physical synchronization. No external sender, device, reference comparison or new soak result. Task 6.2.5 remains separate.

### Paired native impairment replay

On the merged adapter from `19e8a3b`, `cargo test --locked --all-features --test av -- --nocapture` uses production `GstAudio` and `GstVideo`, not the earlier PCM fixture. The accelerated clean replay observed 1,800 pairs after warm-up with zero misses, callback p95 14.875 µs and close 67.583 µs on macOS arm64. The separate null-sink test measured 12 ms with an injected stall.

With seed 42 and virtual 0–60 ms arrival jitter, the impairment replay omitted one slot in every hundred plus two slots at seconds 600 and 601. Of 1,800 scheduled pairs, 1,780 matched at both headless sinks. Audio reported 20 lost, 19 recoveries and no unexpected missing markers. Video reached the next sync marker on its arrival. Audio resumed after the 10 ms reorder wait, at most 70 ms after the next scheduled slot including jitter. Each enqueue occupied one audio packet / 4 bytes and one video frame / 8 bytes. Both queues ended empty and both pipelines reached NULL in 93.125 µs. Recovery is measured on the injected clock, not physical output.

### Real-time headless qualification

[Both wall-clock runs](../../../COMPATIBILITY.md#timed-native-headless-output) completed. The first used the earlier test-only PCM source. The second ran with the production GstAudio/GstVideo adapters, 1,800 measured pairs after warm-up, none missed and 29.041 µs p95 between headless callbacks. The impairment test was added separately without changing the paired timing loop. No physical display, speaker or reference receiver was measured.

After staging, `python3 scripts/check_agents.py` covered 45 components and `openspec validate --all --strict --no-interactive` passed all 13 items.
