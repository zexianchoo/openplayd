## 13. M12 media output

[Parent tasks](../migrate-uxplay-to-rust/tasks.md) · [T12](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Issues](proposal.md#impact)

- [ ] 13.1 [Output routing and synchronization](specs/output-routing-sync/spec.md): verify sink selection, suppression, latency and both clocks.
- [ ] 13.2 [Session gain curve](specs/session-gain-curve/spec.md): extend 11.4 and measure initial, flat and tapered levels.
- [ ] 13.3 [Renderer selection](specs/renderer-selection/spec.md): qualify decode, conversion, color and both sink branches.
- [ ] 13.4 [Display and frame reporting](specs/display-frame-reporting/spec.md): extend 11.5 and verify window behavior, rates and reports.

Begin each task with a failing offline case. Exercise an independent Rust caller and the standalone CLI against the same fixtures. Record all three [evidence sets](design.md#t12-evidence) before closing a row.

### 13.2 Gain curve checkpoint

On f384a6c (11.4) the new CLI cases require previously unavailable range and taper flags. Use `cargo test --offline --locked -j1 --features direct --test native --test direct --test audio --bin openplayd --no-fail-fast -- --test-threads=1 volume_ gain_` on macOS arm64, stable Rust 1.100.1. CLI parser and public library use the same 10000-count PCM fixture. Expect 1778, 3162 and 1000 for default half, tapered half and -40:0 half respectively. The paired memory tests compare decoded direct PCM to unity times 10^(-10/20) and mirrored AAC-ELD to 10^(-12/20) after the limiter. Native readback reports effective dB, not the raw slider. A positive upper endpoint may shape the curve but never boosts the output. The combined 11.4 and 13.2 command passed all eight tests (two each: CLI parser, public API, direct and mirror). PCM values matched those expected. The strict spec check passed all 23 items. ALAC integration, pinned comparisons, real senders and physical output remain unverified.

### 13.1 Routing and sync checkpoint

Base ba74124 after 13.2. macOS arm64, stable Rust 1.100.1. Before adding routing the CLI parser lacked all three new options in the headless regression. The first run waited for the shared validation slot until after implementation, so only the passing result was observed. Repeat with:

~~~sh
cargo test --offline --locked -j1 --features direct --lib --bin openplayd --test native --test direct --test audio --no-fail-fast -- --test-threads=1 volume_ gain_ routing_ audio_resolution suppressed_mirror mirror::sync::tests:: plays_sound_alone teardown_stops_only config::tests::
~~~

35 passed: 10 library tests, 12 CLI parser tests, 4 public API and process tests, 3 direct and 6 paired-native tests. Output was entirely synthetic in memory or null on loopback. No physical device was selected. The non-terminal CLI correctly refused invalid settings before reaching the terminal guard. Valid headless settings reached that guard, never a listener.

- Public routing and CLI: select a named device exactly or reject, never fall back. Ten memory markers arrived on each selected sound output. Suppression delivered no pictures to the display factory, requested 1 fps, and let mirror and direct PCM through. Null video retained 30 fps. Explicit null sound needs no physical factory. The paired mirror reported 250000 and 500000 µs, independent of frame deadlines.
- Virtual deadlines: at 2 s, music +40 gave 2040 ms and mirror -20 gave 1980 ms. Disabled routes returned no wait. Mirror tests cover both ±999 ms and disabled scheduling. A trusted positive offset allows at most 92 additional held AAC-ELD frames above the original 64. No wall-clock timing claim under load.
- Remaining: standalone 11.2 must consume the music clock, gain and parameter API on integration. Its CLI is not part of this branch. No pinned UxPlay comparison, live advertising, physical receiver/device, host-mixer or listening result. These gates remain open.

### 13.3 implementation checkpoint (#6, #21)

2026-12-28, macOS arm64, Rust 1.100.1, based on 60c3698. For the built-in FFmpeg path, append decoder=auto or decoder=software (-avdec, forced h264), bt709 (-bt709) and rgb=default/full/off (-srgb, default no forced conversion) to a route profile. The latter converts at the presentation boundary, not the raw direct YUV pipe. Startup checks bounded executable listings, not screen activity. The CLI does not accept arbitrary factories. Rust hosts using a registry can supply parser, decoder, converter and both sink factories (-vp, -vd, -vc, -vs, -as). V4L2 pairs v4l2h264dec with v4l2convert. A failed open or incompatible readback releases all leases. Hardware choices are unavailable on the built-in player.

Run `cargo test --locked --features direct --lib --test video --test control`. Generated lossless H.264 black/white bars should decode to ten exact unmodified YUV pictures or ten full-range RGB pictures within two codes with BT.709 requested. Fake listings and registries cover missing stages, mismatched decoder/range and cleanup. The [focused replay](../add-receiver-parity/tasks.md#115-offline-implementation-6-21) passed. Initially the RGB conversion lost the BT.709 indication. Applying primaries and transfer after conversion preserved the tags. With and without matrix correction the YUV pictures were byte-exact. Full-range RGB endpoints were within two codes of 0/255. Paired FFmpeg pipes yielded ten pictures and ten 1470-sample stereo blocks at 44100 Hz, one marker per block at the expected 30 fps boundary. These are sample counts, not measured wall-clock sync. Pinned comparison and physical software/hardware paths remain open.

### 13.4 display and reporting (#6, #21)

2026-12-28, macOS arm64, base 489cf16. Mirror -s/-fps/-o map to the independent profile fields in 11.5. Add fullscreen (-fs, windowed by default) or reports (-FPSdata, mirror only). CLI display=default selects no other screen. Hosts supplying their own sinks can match an explicit display index to its capabilities. The CLI checks targets with `openplayd --check-video --mirror-video 1280x720@60:24,overscan,fullscreen,reports`. This does not open a window.

`cargo test --locked --features direct --lib --test native --test direct --test video --test control -- profile checks_video`: expect 48/45/3 received/presented/dropped on a fake acknowledging sink. A write to an external player is a submission, **not** a presentation acknowledgement. Receiver observers get one summary when a mirror stream or profiled direct item retires. Input fps from FFmpeg, local measured cadence, sender fps and configured fps are separate. Synthetic sender input is a binary plist with an fps number over /feedback or a type-5 packet. Ignore reports over 512 bytes within existing transport limits. No raw report logging. The focused replay above passed: 48/45/3 locally, reports independent and bounded, counters reset on reconnect, paired loopback delivery continued. No hardware, Apple wire, physical cadence, reference or suppression claims.

### 13.4 Display refresh readback (#6, #21)

2026-12-28, macOS arm64, Rust 1.100.1, following [11.5](../add-receiver-parity/tasks.md#115-display-refresh-selection-6-21) at `7ddeb67`. The new CLI inspection failed on `0ffbf79`, the route parser still rejected high-refresh requests at `7ddeb67`, and the public readback test could not compile before `Refresh` and the display methods existed.

- `Request::resolve_player(route)` is shared by CLI inspection and startup. `target/debug/openplayd --check-video --mirror-video 1280x720@144:24 --direct-video 1920x1080@240:30` showed the requested Hz and fps pairs, each with `selected=60Hz confirmed=unknown fallback=true`. The player has no display probe. Its software fallback is a target, not evidence of a connected 60 Hz screen. The 30 fps cap and ordinary defaults are unchanged.
- `output::video::Profile::refresh()` starts unconfirmed. `stats::Frames::update_display(caps, supported_hz, active_hz)` accepts a trusted backend snapshot for this output, returns a checked profile for **subsequent** negotiation and updates `frames.report().refresh`. The stream's startup profile stays in `report.profile`. The synthetic case observed 240 configured, 120 selected and 60 confirmed while sender 30 fps, ingress 20 fps and one acknowledged presentation stayed separate. An absent reading is `None`. Invalid snapshots and `disconnect_display()` clear selection and confirmation. Reconnection rechecks the original request, including display identity. There is no OS mode change, automatic hotplug detection or live stream renegotiation.
- The built-in receiver's `observe_video` summary carries unconfirmed refresh alongside the existing source, decoder and frame fields. Generated H.264 on loopback into memory with a simulated 240→120 Hz fallback retained a 30 fps source and 15 fps decoded target across a stalled seek. Eight post-seek frames advanced by two source numbers each. No physical presentation was acknowledged.

Reproduce the focused headless checks (11 direct and 10 mirror-only passed):

~~~sh
RUST_TEST_THREADS=1 cargo test --offline --locked -j1 --features direct --lib --test direct --test video --test native --bin openplayd --test control -- high_refresh checks_video route_scoped profile_counts profile_reaches_info profile_window_flags a_profiled_seek
RUST_TEST_THREADS=1 cargo test --offline --locked -j1 --features discovery,mirroring --lib --test video --test native --bin openplayd --test control -- high_refresh checks_video route_scoped profile_counts profile_reaches_info profile_window_flags
~~~

`cargo fmt --check`, offline locked `-j1` default build and tests, and all-target Clippy with warnings denied for default, `direct` and `discovery,mirroring` passed. Feature test runs were restricted to the above synthetic cases. No reference, physical output, sender compatibility or T12 completion claim.
