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
