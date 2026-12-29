# Receiver qualification runbook

**Plan, not a pass report.** [Tasks 16.1 to 16.5](tasks.md) test the same candidate at distinct boundaries. Start with one working route. Add each [inventory](../migrate-uxplay-to-rust/parity.md) row as its implementation lands. Record missing steps instead of inferring that a working route proves another one.

| When | Boundary | Required evidence |
| --- | --- | --- |
| Each PR | Deterministic contracts, simulated sender, detector controls and short receiver smoke | Correct decisions, negative cases, measured decoded output and teardown. No devices. |
| Scheduled and before release | Dedicated headless workers, one timed process per worker | Full MP4 and HLS runs, external crate and CLI, output backends, controlled faults and soaks. |
| Before claiming a match | Pinned upstream and candidate, one at a time | Matched observable behavior for defaults, switches and implicit routes, or a named difference. |
| Before claiming device support | Operator-led trial on dedicated equipment | Actual sender, negotiated route, observed screen and speaker output, recovery and verified restoration. |

Keep routine jobs silent, noninteractive, loopback-only and free of displays, real audio devices, radio advertising and multicast. Use temporary private directories, generated clear media, synthetic identities and scoped fixture credentials. Block a route that cannot be isolated. Never relax production URL restrictions for tests. Reserve live discovery, real devices and public services for explicitly authorized manual work.

## Entry points

**Planned, 16.1.** Build the release binary and a separate Cargo application outside the workspace against the same revision and feature set. The application must compile against public exports only, without internal modules or test helpers. Record binary digests and dependency versions. Drive each executable from a third process. Do not call session handlers directly.

1. Snapshot open ports, workers, children, outputs and scratch files. Construct two library instances. Expect no change before start. Reject invalid settings without side effects. Test CLI help, version, config precedence and invalid arguments separately.
2. Start one instance on assigned loopback endpoints. Start another with a conflicting bind, then with distinct ports. Verify failure isolation, capabilities and concurrent ownership. Denied or expired authorization must not open outputs. Repeat with optional features disabled.
3. Send the same authorized fixture to each entry point in turn. Capture output **after** the selected decoder, converter, gain and sink stages using isolated virtual devices or a test backend. Check timestamps against the source manifest with an independent reader. A memory callback before a renderer cannot qualify that renderer.
4. Inject a blocked sink, disconnect and stop during startup, playback and shutdown. Verify bounded cleanup, immediate same-port restart and no prior frames or grants. Repeat through the CLI's normal termination path. Compare typed outcomes against observable CLI behavior, not private state.

## Offline execution

**Short functional check, 16.2.** See the [CLI and public consumer sender](../../../scripts/e2e/README.md) for build commands. `python3 -B -m scripts.e2e.sender` needs the 16.1 consumer with clear ingress. `--entry cli` runs the executable alone. Probe refusal, PCM and decoded H.264 over loopback are not evidence of native playback or device timing.

**Existing commands** from the repository root. Use Python 3.10+, Rust and FFmpeg with libx264. The [continuity harness](../implement-direct-airplay-playback/harness.md) uses a simulated paired sender, the real direct receiver and FFmpeg, with outputs in memory. It does not exercise the shipped CLI, an Apple sender, TLS, physical sinks or a public service. The self-test does not run a player.

```sh
cargo test --locked --features discovery,pairing --test native
cargo test --locked --features discovery,mirroring --test native
cargo test --locked --features direct --test direct
python3 scripts/check_continuity.py --self-test
python3 scripts/check_continuity.py --player receiver --cases plant-repeat failed-replacement
```

Full timing suite, outside the short PR job. Run formats on separate quiet workers or sequentially. Preserve every attempt. The current set has 21 MP4 and 22 HLS cases twice, plus 15 focused repetitions. Reconcile results by case name, not just by total.

```sh
python3 scripts/check_continuity.py --player receiver --formats mp4 --runs 2
python3 scripts/check_continuity.py --player receiver --formats hls --runs 2
python3 scripts/check_continuity.py --player receiver --cases slow run-dry --runs 3
python3 scripts/check_continuity.py --player receiver --formats hls --cases slow-6s-segments --runs 3
```

**Planned extensions, 16.2.** Repeat the applicable matrix through both entry points above. Add an isolated HTTPS fixture with a test-only trust root, valid and refused certificates, range reads and reconnection after seeks. Never disable certificate checks. Log counts and timings rather than media URLs. Calibrate the detector on healthy play and deliberate pause. It must catch repeated pictures, missing pictures, frozen video after a seek and missing sound. If a control fails, reject the run.

| Tasks | Stimulus | Independent observation |
| --- | --- | --- |
| 11.1, 12.4 | Enroll, restart, authorize again, revoke, race old approvals with a different sender. Vary credentials and lists. | Only an eligible current owner receives output. Audit private store permissions and recovery from corruption. |
| 11.2, 11.3 | Known ALAC samples without video, reordered packets, rapid track changes and late or absent cover. | Exact clean pre-gain PCM and sample count, no video dependency, correct current metadata and cover only. |
| 11.4, 13.2 | Sweep initial level, flat and tapered gain, ceiling, mute and reconnect. | Compare captured sample amplitude and readback with the specified curve. No change to host volume. |
| 11.5, 13.3, 13.4 | Resolution, refresh, codec, geometry and color charts, unavailable plugins and disabled sinks. | Parse actual negotiated streams and measure output dimensions, orientation, cadence, colors, backend and reports. |
| 12.1 to 12.3 | Change config sources, run concurrent identities, conflict ports, remove a simulated interface. | Check effective settings, bound ports and simulated discovery records and withdrawal. Radio visibility requires a device run. |
| 13.1 | Select or suppress each output, alter offsets, clock source and latency. | Count samples and frames on each isolated sink, compare signed timing changes, require no unintended output. |
| 14.1 | Switch language and player, seek, then replace the clip. | Distinct generated markers identify the selected track, fallback and clip. |
| 14.2 to 14.4 | Competing senders, feedback loss and stale timers, interrupted disconnect and window teardown. | Only the accepted owner can make progress. Check release, retained frame policy and inhibition cleanup on a mock desktop, then real hardware separately. |
| 15.1 to 15.4 | Explicit recording, dumps, forwarding and sidecars. Rotate, fill a bounded scratch volume and stop. Repeat disabled. | Reopen files with an independent decoder, compare packet bytes and timestamps, inspect only assigned loopback collectors, verify private file replacement, expiry and zero disabled exports. |

## Measurements

Use time-coded 120 s clips with unique frame IDs and audio markers. Keep a monotonic trace of input faults, commands and actual output. Check each fault reached the relevant request or exhausted buffered media. A timer firing alone is not proof. Preserve the first mismatching frame, sample or resource count. Apply stricter feature-specific gates where applicable.

- Seek forward and back, four times within 14 s, scrub rapidly, seek while paused and near the end, finish, replace the clip and recover from failed replacement. On healthy input require picture and sound within 3 s of the settled request or resume, within 1 s of target. Require 5 s of progress where enough content remains. Reject stale output from superseded requests.
- Fail a healthy run for an unintended freeze or sound gap over 2 s, or absolute sound/picture separation over 150 ms. A deliberate pause must not be a freeze. Acknowledgments, increasing timestamps on repeated frames and player state alone are insufficient.
- Delay, drop and refuse requests. Run at 0.7 times media rate for 35 s, including HLS with 6 s segments. Require progress despite buffering. Drain the buffer twice **without seeking**, proving both interruptions. Resume within 5 s of restored input. Separately seek, pause and stop during verified starvation and reconnect.
- Try a one-byte trickle, seek away and back, then try 20 seeks before recovery. Require a terminal error within 15 s for a dead or permanently trickling source. Check the separate 60 s ceiling for steady useful bytes without a picture. Measure these from the start of the affected wait, not each retry.
- Require stop and session resource release within 2 s. Recheck one second later for late output, workers, children, sockets and stale fetches. Confirm the counters detected active playback before trusting their return to baseline.

## Reference comparison

Start with the [upstream receiver checks](../export-receiver-media/evidence.md#153-uxplay-test-receivers-2026-12-29) for `-artp` and `-vrtp`. Record a decoder or plugin failure separately from a sender or receiver failure. A working test pattern alone says nothing about delivered pictures. For the [v1.73.7 HLS route](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/README.txt), use the iOS YouTube app on both receivers, check language choice, seek, replacement and end-of-stream, then verify reconnect. A generated HLS pass, an MP4 URL or browser mirroring cannot fill that row. Compare synchronized mirroring separately from audio-only ALAC, including the effects of gain, mute, pause and resume.

`python3 -B -m scripts.e2e.reference --list` checks local inventory coverage. `--compare reference.json candidate.json` compares normalized, previously collected observations. It never starts UxPlay. See [record formats](../../../scripts/e2e/README.md).

**Planned, 16.3.** Use the [frozen build record](../migrate-uxplay-to-rust/reference.md) and [comparison protocol](../migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned). Map every documented switch, configuration default and implicit sender behavior to its task, case, platform and expected observations. Compare the pinned help, manual and parser when updating the inventory. A new, removed or unmapped behavior requires review before moving the pin.

Run the unmodified reference first, restore baseline, then run the candidate with equivalent settings, sender, fixture, sink and timing method. Use safe authorized flows only. Compare discovery, decisions, negotiated formats, observed media, failure behavior and cleanup. Normalize incidental values such as session IDs, not meaningful differences. Retain paired records with exact revisions and feature flags. Mark unmatched prerequisites blocked and deliberate deviations different, never passed. Prove the comparison detects a missing mapping and a changed expected result.

## Physical journeys

**Manual only, 16.4.** Obtain owner approval for the dedicated test network, display, audio route and trial window. Verify idle state, safe volume, a working previous route and a tested restore command. Snapshot settings privately. Arrange an independent time-limited rollback before changing services. If authorization, an idle slot, measurement equipment or rollback is missing, stop before making changes. Never interrupt an active session.

1. Run each claimed iPhone, iPad and Mac sender version separately. Browse, identify the intended receiver, cancel pairing, pair successfully and reconnect. Test restart, trust, revocation and competing sender policy. Confirm disappearance after shutdown. Test BLE separately on supported hardware.
2. Use OS Screen Mirroring with the marked clip. Check physical picture, orientation changes, sound, visible freezes, disconnect and reconnect. Test extended desktop separately where offered. Measure each claimed output profile, including hardware paths and real desktop cleanup.
3. Use the native AirPlay picker for a clear ordinary video, then the native YouTube app with the authorized public Blender film in the [device procedure](../qualify-youtube-playback/specs/youtube-device/spec.md). Require at least 60 s of moving picture and audible sound per route, pause/resume, forward and backward seeks, clip change, stop and reconnect. Confirm direct playback from receiver-side route evidence as well as the sender. A Cast target, fallback to mirroring or missing picker does not pass direct playback.
4. Play standalone lossless audio without mirroring. Check actual sound, track changes, missing artwork, volume and mute at a safe output level. Confirm no stale display on disconnect. Verify opt-in exports only on owned synthetic content, never public streams.
5. Repeat the applicable recovery cases on an isolated controlled source. Use a calibrated shared timebase to observe physical screen flashes and speaker pulses. If a public origin cannot reproduce a fault, keep that result separate. Do not manipulate public services or unrelated traffic.
6. On success, failure or cancellation, stop the candidate, withdraw discovery, restore original services, settings and routes, and verify prior discovery and playback with the operator. Record restoration. A failed restore blocks further trials.

The optional `python3 scripts/check_youtube_playback.py` checks the anonymous web player only, not the receiver. Run it manually only when approved. Record unavailable media, blocked seeks and platform restrictions without crediting a native route.

## Web movie handoff

**Required for direct MP4 and direct HLS, 16.4.** Apply all [physical preconditions and rollback steps](#physical-journeys). Use an authorized HTTPS test site with a normal watch page, native HTML video controls and separate clear MP4 and finite HLS fixtures. Use the marked 120 s clips and [measurement limits](#measurements). Never relax address or TLS policy. No commercial subscription, saved browser profile or third-party content is required.

1. As a control, play the page locally in an isolated browser. Verify distinct decoded pictures, a held frame during pause, a changed marker after a seek and progress on resume. Close the browser and remove trial data. This is a browser result only.
2. On the actual Apple sender, navigate to the page in Safari, not the asset. Select the receiver in the video player's AirPlay picker. Observe the receiver's direct session and confirm the expected media format. Verify the physical journey for each format separately, including 60 s of actual moving picture and corresponding sound. Record browser and sender versions, fixture digest, marker readings, first failure and recovery. Never store page addresses, cookies, tokens or private media.
3. Test a page with external playback disabled and an unsupported media fixture. Record an absent picker as blocked, never a pass. Confirm no receiver-side page navigation or scraping, no credentials requested and no unauthorized playback. Try a fresh supported clip; verify no old frames, audio or requests survive replacement or stop. Restore and verify the prior route.
4. Save independent `cli/device` and `cli/web-device` reports for the exact candidate. A browser-only player, a shared page opened on another computer, a synthetic sender or a mirror cannot fill the web-device cell. Record any observed fallback separately.

## Soaks and release evidence

`python3 -B -m scripts.e2e.release claim.json` emits mandatory cases and manual checks. Add `--attempts attempts.json --artifacts reports` to verify one reviewed combination. This [offline validator](../../../scripts/e2e/README.md) does not collect the required soaks or operate devices.

**Planned, 16.5.** Run 100 complete authorized connect, play, stop and reconnect cycles per claimed route. The existing OPTIONS soak is not this test. Record queue peaks against configured bounds, sample resident memory every ten cycles and investigate growth. Require zero leaks, deadlocks, panics and unexpected disconnects. Apply the teardown budget every cycle.

For each clean A/V path, warm up for 10 s then measure one synchronized flash/tone pair per second for 30 minutes. Require 1,800 pairs, zero misses and p95 absolute separation at most 80 ms. Report sink measurements and physical observations separately. Repeat with fixed seeds for jitter, 1% loss and a 2 s outage, separately from clean statistics. Record recovery time, drops and terminal state.

Use the [evidence record](../migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case) per attempt. Index Linux, macOS, Windows and FreeBSD by architecture, build digest, feature set, backend and plugins, entry point, sender version, route, case and evidence tier. Include the fixture checksum, repeat number, observed timing, expected limit, first failure, rollback result and reviewer. Keep sanitized counts and traces, not PINs, addresses, keys, URLs, identifying metadata or captured private media.

Publish **pass**, **fail**, **blocked**, **invalid**, **different** or **not run** per cell. Busy workers, sleep, missing observations or bad controls invalidate timing. Preserve failed attempts beside retries. Time-bound jobs and collect cleanup results even on failure. Check that missing rows, wrong builds and failed rollback prevent promotion. A passing build is not a device result. Only reviewed, complete evidence for the exact claimed combination belongs in [compatibility results](../../../COMPATIBILITY.md).
