# T13 local checks, 2026-12-28

Specification-only, macOS arm64, stable Rust 1.100.1. No reference, LAN,
physical sender, media device, GUI or system policy changes. Related issues
and independent/device gates remain as listed in [proposal](proposal.md).

## 14.1 Direct HLS

Use `Receiver::with_direct_hls` with `Hls::new(HlsPlayer::Native, "fr:es:en")`,
or append `--hls-player native --lang fr:es:en` to direct options. The CLI
alone uses LANGUAGE if there is no explicit preference. `--lang original`
suppresses it. A sender may explicitly mark a rendition with ORIGINAL=YES
(a local extension, not inferred from DEFAULT, the name or the language).
Fallback is identified original, declared default, then playlist order.
Selection matches exact tags and base-language requests against regional
tags within the variant's group. Ambiguous in-band tracks are not selected.
Playbin 2 and 3 are refused, not silently redirected to FFmpeg. No confined
GStreamer HLS backend is available here.

Parser-only regression first failed on original versus default, then all
seven isolated HLS/playlist tests passed with rustc. Repository map and
strict change validation passed. To reproduce and extend with generated
AAC markers and numbered video on paired loopback:

    cargo test --locked --features direct --lib direct::
    cargo test --locked --features direct --bin openplayd explicit_hls
    cargo test --locked --features direct --test direct -- language original_audio
    python3 scripts/check_continuity.py --formats hls --cases failed-replacement

The paired generated cases passed with real FFmpeg and memory outputs. Distinct
400, 800 and 1200 Hz markers survived seek and replacement. A stalled selected
track did not reach the replacement output. The CLI checks configuration, not
output to a live device. Full continuity still needs a quiet host.

## 14.2 Output ownership

One OutputGate per receiver. Hold is the default, use Receiver::with_ownership
or --takeover to opt in. The mirror stream setup is checked before claiming,
not at socket open or pairing. A competing direct load must prove playable via
the checked relay within two seconds. The prepared relay is reused. A changed
generation, invalid target, denied format or stale grant cannot claim it.
The old control reader is cancelled, and only dropping its output lease after
cleanup allows another owner. Cleanup failure is fail-closed. A route change
on the same control socket is refused until stop, not a self-takeover.

Two isolated gate tests passed with rustc on loopback (hold, expired grant,
concurrent setup, stale generation, inter-route cancellation and cleanup
failure). Paired and CLI checks:

    cargo test --locked --features direct --lib session::ownership
    cargo test --locked --features direct --bin openplayd takeover
    cargo test --locked --features direct --test direct -- takeover only_the_sender

The paired hold and takeover tests passed in the same five-test run with
14.1. Invalid format did not interrupt the owner and late disconnect did not
stop the new output. Do not infer timing from a loaded machine.

The music route is not in this base. Its stream must use the same gate after
format checks and keep the lease until the last worker and output drop.
No physical sender, reference or independent cross-route acceptance yet.

## 14.3 Feedback recovery

Receiver::with_feedback_timeout(FeedbackTimeout::default()) selects the
15-second compatibility timeout. The CLI equivalent is --reset 15. Zero
keeps grant and request deadlines but disables feedback expiry. Ordinary
receivers without this opt-in keep the previous behavior. Only authenticated
/feedback on the owning control connection renews a lease. A timeout returns
through ordinary connection cleanup, not source recovery.

    cargo test --locked --features direct --lib --bin openplayd --test direct -- session::ownership session::feedback direct::playlist direct::hls config::tests owner_feedback

Includes fake-clock checks for stale wakeups and grant expiry during takeover,
plus a paired paused load with no origin data and a second sender. All 12
library cases, 12 CLI parser cases and the paused-input reconnect case passed
in the focused run. Expiry was checked before, at and after the deadline. The
other authenticated socket could not renew the owner's deadline and could
start a new load after expiry without restarting the receiver. No device or
reference timings.

## 14.4 Fake desktop backend only

Use session::desktop::Desktop with an explicit Backend. Supply a clone of its
OutputGate to Receiver::with_output_gate. Call begin_current synchronously at
output open for each generation, including music, before queueing any work.
Present only for the current video generation. Stop before releasing the
output lease. Normal retention clears pixels. Offline freeze can keep the
last frame until another owner arrives. Shutdown closes retained surfaces
and ends receiver-lifetime inhibition. Surface and inhibition handles own
their release on drop. The test backend uses counters, surface IDs and a
single fake pixel. No OS adapter or process-wide setting is involved.

The process player cannot promise retained windows or control inhibition.
--retain-window, --freeze-offline and --screensaver 0/1/2 are refused before
startup. --no-freeze expresses the existing close-on-reset behavior. Do not
advertise desktop support on this backend.

    cargo test --locked --features direct --lib --bin openplayd --test direct -- desktop

Three fake lifecycle tests, one CLI parser test, the binary refusal test and
per-generation direct writer rebinding passed. Seven selected native cleanup
and denial regressions passed alongside them. No real desktop or reference
was used. For the complete focused runs use these commands, one at a time:

    cargo test --offline --locked -j1 --features direct --test direct -- language original_audio takeover only_the_sender
    cargo test --offline --locked -j1 --features direct --lib --bin openplayd --test direct -- session::ownership session::feedback direct::playlist direct::hls config::tests owner_feedback
    cargo test --offline --locked -j1 --features direct --lib --bin openplayd --test direct --test native -- desktop grant_expiry carries_frames_to_the_output_until_teardown teardown_stops_only_the_named_stream refuses_steps_out_of_order authorized_disconnect

Results: 5, 25 and 13 passes respectively across the implementation slices,
including one repeated CLI case. The final run included the per-clip writer
reset and retained probe progress handle. All ran with RUST_TEST_THREADS=1.
Formatting of touched Rust paths, map (72 components), diff whitespace and
strict OpenSpec validation (23 items) passed. Full suites, lint and continuity
remain integration gates. Host contention rules out timing qualification.

### 14.2 Portable takeover observation, PR #55

Windows run 52397823815 timed out reading the receiver socket while its clone
was shut down. Both takeover tests now observe EOF on the previous sender's
socket instead. They still require the same two-second bound, grant and lease
checks, and reject stale contenders. No receiver behavior changed. On macOS
all four `cargo test --locked --lib session::ownership::` cases passed, then
passed 50 more runs of the test executable. This tests loopback shutdown,
not a real sender or a timing qualification.
