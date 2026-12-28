## 11. M10 receiver parity

[Parent checklist](../migrate-uxplay-to-rust/tasks.md#11-m10-receiver-parity) · [T10](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [scope and issues](proposal.md#impact)

- [ ] 11.1 [Persistent pairing](specs/persistent-pairing/spec.md): [implementation, provider review and offline checks](trust.md). OS storage qualification, integration and device reconnects remain open.
- [ ] 11.2 [Standalone ALAC](specs/standalone-alac/spec.md): negotiate music without video, compare decoded PCM exactly and test loss, interruption and sink cleanup. Confirm an audio-only selection from each sender. [11.2 implementation and evidence](music.md).
- [ ] 11.3 [Now playing and artwork](specs/now-playing-artwork/spec.md): present bounded metadata and artwork, test stale covers, malformed images and teardown, then check real track changes. [Offline progress and blockers](specs/now-playing-artwork/spec.md#offline-implementation-evidence-113-2026-12-28).
- [ ] 11.4 [Sender volume](specs/sender-volume/spec.md): replace constant reads and acknowledged no-ops with applied gain, mute and readback. Measure all supported sound routes and verify the TV mixer stays unchanged.
- [ ] 11.5 [Video profiles](specs/video-profiles/spec.md): implement profile selection, transforms, decoder checks and delay adjustment. Qualify each supported combination against actual output, including seek and stall recovery.

## Order and evidence

Follow the [library implementation plan](design.md#implementation-plan). Test each feature through the public Rust API and through the CLI. Check the [upstream inventory](../migrate-uxplay-to-rust/parity.md) before claiming parity.

11.1, 11.2 and 11.5 can start independently on M8/M9. Use ephemeral pairing for 11.2 until 11.1 is ready. Start 11.4 on the existing mirror and direct paths. Finish its music coverage and integrate 11.3 after 11.2.

For each task, first add a failing case, then record the revision, exact commands, expected and observed values, platform, route, backend and blockers here. Follow the [comparison protocol](../migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned). Keep offline, reference and device results separate. Do not check off a row on simulated evidence alone.

**Status:** see each task’s evidence for implementation progress. No M10 reference comparison or device result yet. Existing mirroring and direct-video results are not M10 evidence.

### 11.4 Sender volume checkpoint

Starting revision c120b0d, macOS arm64, stable Rust 1.100.1. The baseline acknowledged writes on silent routes and returned a fixed 0 dB. Added paired replay tests before changing those handlers. Offline evidence only, no pinned reference or physical runs. Music needs 11.2. Existing playback results are not T10 evidence.

- The first offline baseline run of the new paired tests timed out during dependency compilation (600 s, before tests). The two unconditional 200 responses are visible in the baseline handlers. The new handlers commit one bounded update synchronously. The PCM worker snapshots it before a complete block, never across sink I/O. There is no asynchronous volume request queue. Only the audio worker holds the strong playback handle. Seek and pause retain it, replacement and teardown retire it.
- Reproduce: `cargo test --offline --locked -j1 --features direct --test native --test direct --test audio --bin openplayd --no-fail-fast -- --test-threads=1 volume_ gain_`. This covers the public s16le ramp, paired AAC-ELD against independently decoded samples, paired FFmpeg loopback against a repeated beep, stale owners, mute, invalid input, seek, reset and CLI parsing. Expect -6 dB to produce 5012 per 10000, the -12 dB limit 2512, mute and slider bottom zero. After the [13.2 extension](../configure-media-output/tasks.md#132-gain-curve-checkpoint), the incremental run passed all eight tests including both paired paths. No system volume verification or Apple compatibility claim.
- Strict OpenSpec passed 23/23. Repository map passed with 73 paths. Scoped rustfmt and whitespace checks passed.

### 11.5 offline implementation (#6, #21)

2026-12-28, macOS arm64, stable Rust 1.100.1, base c120b0d. --mirror-video and --direct-video accept independent WxH[@Hz][:fps] targets after the bind pair. The former maps -s/-fps to the screen dictionary (refresh period in seconds) and optional ,overscan maps -o to overscanned. The latter selects the picture geometry and cadence used by FFmpeg, not a system mode. Screen discovery still claims the existing codec set. No HEVC/4K advertisement. The CLI caps at 1080p30. A host can supply checked 60 fps limits to the library, not evidence of that rate on a device.

Check with `cargo test --locked --features direct --test native --test control --test video --bin openplayd`. The paired regression offers HEVC, oversized width and an invalid frame ceiling alongside sound. Expect 501 before either output opens. Unspecified offers retain M9 defaults. `openplayd --check-video --mirror-video 1280x720@60:24,overscan --direct-video 1920x1080` inspects targets only without binding or opening an output. The focused offline run below passed: 501 with neither output opened, independent fields in /info and CLI target inspection. Pinned reference, physical devices and continuity qualification not run. No T10 completion claim.

Transform follow-up to bc14e7c: optional comma-separated hflip/vflip (-f), rotate=90/180/270 (-r) and crop. Flips precede rotation. Direct transforms before its raw video pipe and mirror in the player. Direct delay=-500..500 is a sample offset after resampling, with new decoder and output pipes on explicit seek. Mirror sync belongs to 13.1, not a second delay. Direct profiles require at least 4 fps to bound each PCM write. Generated FFmpeg 16×8 YUV quadrants to 16×16 yielded fit corners 210/88/144/32 and black bar 16. Centre crop gave 213/85/147/29 and no bar. No screen or speaker. Run `cargo test --locked --features direct --lib output::video` for the corresponding Rust fixture and ±40 ms impulses, and `cargo test --locked --features direct --test direct a_profiled_seek` for generated 30→15 fps recovery after a blocked sink. Both passed, including retirement of the stalled profiled pipes.

Offline replay for bc14e7c, 60c3698, 489cf16 and bfc54bf with the RGB tag correction in this checkpoint: `RUST_TEST_THREADS=1 cargo test --offline --locked -j1 --no-fail-fast --features direct --lib --bin openplayd --test video --test native --test direct --test control -- profile output::video forced_decoder opens_the_selected checks_video targets_are route_scoped descriptions_come`. All 15 selected tests passed (6 library, 1 binary, 1 control, 1 direct, 3 native, 3 video). Generated clear fixtures, paired loopback and fake capabilities only. See [13.3 and 13.4](../configure-media-output/tasks.md) for color and reporting observations.

### 11.5 Display refresh selection (#6, #21)

2026-12-28, macOS arm64, stable Rust 1.100.1, base `0ffbf79`. Synthetic capabilities, loopback `/info` and an inert player stub only. Before the change `high_refresh_is_not_implied_by_a_higher_ceiling` accepted an unlisted 144 Hz under a 240 Hz ceiling. The player regression then rejected a validated 60 Hz fallback because it rechecked the original preference.

- `Request::resolve` remains strict and requires an exact capability above 60 Hz. `Request::resolve_display` accepts at most 255 rates (1..255 Hz) supplied for the selected display **at this geometry**. Prefer the exact target. Only 240, 144 and 120 Hz preferences may step down, to the highest listed lower tier among 144, 120 and 60. No probing, mode switch or selection by device name. `Profile::target()` retains the preference. `Profile::selected_hz()` is the negotiation target, not actual output.
- `cargo test --offline --locked -j1 --test video` passed all 11 tests at this checkpoint. Sparse sets, invalid entries, mismatched displays, frame memory and fps limits are covered. The built-in software profile remains 1080p30 or less. Even with injected capabilities the existing 60 fps hard limit remains.
- `cargo test --offline --locked -j1 --features direct --lib --test video --test native -- --test-threads=1 high_refresh profile_reaches_info targets_are profile_window_flags` passed 7/7. Mirror periods were 1/240, 1/144, 1/120 and 1/60 seconds with maxFPS 24. Direct picture rate stayed 30 on the fallback cases. Software player arguments were unchanged and a foreign 240 Hz selection was refused. No reference, continuity, Apple or physical evidence. T10 remains open.
