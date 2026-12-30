# M7 compatibility report: integration in progress

**Issue #8: T7 blocked.** No AirPlay sender, media backend or receiver OS is certified. The current [wire contract](openspec/specs/rtsp-control/spec.md) covers local, bodyless RTSP with OPTIONS only. This is a working record for the [release checklist](MAINTAINING.md#m7-release-checklist-issue-8), not a release or a completed sign-off.

No Apple device is supported yet. One Mac has mirrored its screen to the experimental `--mirror` mode in short runs, and has sent sound to a test build of it, described next. Sound is optional (`--sound`), and its timing against the picture was only tested with a simulated sender. Pairing with `--native` has only been tested with simulated senders.

## iPhone to Mac screen mirroring

A physical iPhone paired by PIN and the operator confirmed a visible picture on macOS 27.3 using the [silent QA receiver](openspec/changes/implement-m9-mirroring/tasks.md#physical-iphone-to-mac-december-29-2026-utc). A [second trial](openspec/changes/implement-m9-mirroring/tasks.md#iphone-mirror-counters-december-30-2026-utc) counted decoded audio samples with `--null-sound`, which discards them. Neither trial verifies audible output, reliable reconnects or the full release matrix.

## `--mirror` with a real Mac

**Short runs, not support.** On December 25, 2026, release builds ran on the same Mac as the sender, on macOS arm64.

| Commit | Observed |
| --- | --- |
| `3983bba` | The Mac paired with the 4-digit PIN, then reported that it could not connect. Its log showed that `/info` described no display. |
| `4a407c2` | With a display described, the Mac paired and mirrored for 33 seconds, until the receiver was stopped. A 960x540 `ffplay` window showed the desktop and a moving test pattern. Ctrl+C (SIGINT) stopped the receiver and closed the window. |
| Local test build | With `--sound` and feature bits 9 and 21 added, the Mac mirrored and sent a 1 kHz test tone. After the first second, it decoded to a steady 1000 Hz at one level for 23 seconds. The player's audio output was a dummy, so nobody heard it. |

Delay and frame rate were not measured. Sound through a speaker, sound and picture timing, rotation, reconnect, long runs, other players and iPhone mirroring were not tested. This is not a T9 pass.

## `--direct` with a simulated sender

**No Apple device or YouTube app has tried it.** On December 26, 2026, on macOS arm64 with FFmpeg 8.0, a simulated sender played generated videos from a loopback server. See the [task evidence](openspec/changes/implement-direct-airplay-playback/tasks.md#evidence). The advertised feature bits (0 and 4, and 9 with sound) and the request formats come from other programs, not from observing an Apple sender.

## Temporary probe with a real Mac

**These are probe results, not support.** The probe is test code on the `m9/probe` branch, not in `main`. All runs were on December 25, 2026. The receiver ran on the same Mac as the sender. The sender reported `AirPlay/1015.8.1`. Its model and macOS version are not in the run notes.

| Run | Probe commit | Observed |
| --- | --- | --- |
| 5 | `e873910` | First pairing, with a 4-digit PIN. The Mac then closed the connection before mirroring. |
| 9 | not recorded | With fewer advertised features, a 4-digit PIN paired and a 6-digit PIN failed. |
| Unnumbered | `b0338a9` | Mirroring started. In 15 seconds, 417 video frames arrived and every one decrypted. They were counted, not shown. |
| 13 | `a7f4d56` | No picture was seen. |
| 14 | `e7aa503` | 878 frames decrypted. A 960x540 ffplay window showed the Mac's desktop, legible and in the right colours. |

Limits of these results:

- The screen was static in run 14. Motion and delay were not shown or measured.
- Sound, rotation, reconnect, long runs and iPhone mirroring were not tested.
- An iPhone (`AirPlay/1005.13.1`) connected to earlier probe versions over Wi-Fi but never paired. The notes record no iPhone run with the settings that later worked for the Mac.
- `--native` uses 6-digit PINs and does not advertise the features this Mac needed, so this Mac is not expected to pair with it. `--mirror` does both.
- No screenshots are published, because they show a private desktop.

Sources: run notes on [#20](https://github.com/zexianchoo/openplayd/issues/20) for pairing and [#21](https://github.com/zexianchoo/openplayd/issues/21) for mirroring. See also the [M8](openspec/changes/implement-m8-pairing/tasks.md#task-92) and [M9](openspec/changes/implement-m9-mirroring/tasks.md#evidence) records.

## Local qualification, December 28, 2026

`c66348c70d01977ad6ede5249811febcab2a349f`, macOS 27.3 arm64, Rust 1.100.1, Python 3.14.6, FFmpeg 8.0. Specification checks, not a reference comparison. Review pending.

**Physical gates blocked.** The [two-host discovery attempt](openspec/changes/implement-m2-discovery/evidence.md#trusted-lan-attempt-december-28-2026) failed at the receiver's multicast send before registration. No iPhone or Mac AirPlay picker, pairing or media route was verified. The Mac's iPhone Mirroring application is not an AirPlay sender test. No physical display, speaker, interruption, reconnect or teardown measurements. Keep T2, T5, T7, T8 and T9 open.

**Clear loopback only.** Built the default debug CLI and separate public consumer using the [short sender procedure](scripts/e2e/README.md). `python3 -B -m scripts.e2e.sender` passed all 16 cases initially and in ten additional rounds. `validate_reports` checked both sets each time. Each entry produced 2,048 exact stereo frames and eight clean pictures from each video publisher. Planted silence first differed at frame 1,024 and repeat and omission at picture 3. No earlier intermittent failure was reproduced. Every port rebound.

| Entry | Executable SHA-256 | Maximum TEARDOWN to EOF | RSS KiB before TEARDOWN every ten sessions |
| --- | --- | --- | --- |
| CLI | `e95db77d0540cd178f19beabdc0eba984b579185384ded3a1b659e555ab70988` | 17.364 ms | 5344, 5456, 5520, 5520, 5520, 5536, 5536, 5536, 5536, 5536 |
| Consumer | `aab835b0c9537825b0c9450d3cfb51e3a239fb8f61fa99abb2da10186ad70164` | 15.388 ms | 2176, 2288, 2368, 2368, 2384, 2384, 2416, 2416, 2416, 2416 |

For this separate lifecycle check start each binary with `--receive l16 0 --sessions 100` using `scripts.e2e.sender.running`. Call `scripts.soak_ingress.publish` for markers 1 through 100. After each of the first 99 EOFs, `lsof -nP -a -p CHILD_PID -iTCP -FT` showed only the listener. After the last, `scripts.e2e.sender.finish` observed exit 0 and successful rebind for each. All 400 expected bytes matched in order. RSS grew initially, then held steady for at least four observations. This does not measure internal worker or registry counts, simultaneous A/V or leak freedom.

**Timed headless output.** GStreamer and base plugins 1.28.10, `tests/av.rs` SHA-256 `fc0e1d70c0bac55e917bbb0b65039279ce9cc3d7dcdc1546b5484408cfc1933b`. `cargo test --locked --features gstreamer --test av realtime_native_soak -- --ignored --nocapture` passed. The [headless procedure](#timed-native-headless-output) took 1,810.005 s including warm-up. All 1,800 measured pairs arrived, p95 absolute callback difference 35.666 µs, both pipelines NULL after 6.151 ms. Queue peaks were one 4-byte PCM packet and one 8-byte RGBA frame. This measures sparse software callbacks, not physical output, ffplay, HD throughput or network synchronization.

Separately, `cargo test --locked --features gstreamer --test gstreamer --test av --test t5 --test video -- --nocapture` passed 32, with the timed case ignored. The seed-42 virtual-clock appsink replay omitted 20 markers (1% loss and a two-second outage), observed 1,780 pairs and 19 recoveries, and took at most 70 ms of virtual time to recover from the next due slot. Close took 208 µs.

## Integrated local checks, December 21, 2026

On macOS arm64, the [combined suite](openspec/changes/integrate-receiver-runtime/tasks.md) passed T0 restart, T1 framing, offline discovery, session lifetime, audio, video and local HLS controller tests. An independent FFmpeg publisher delivered 176,400 PCM bytes and ten H.264 frames (864,000 decoded YUV bytes) exactly. The one-shot receiver is loopback-only. Local clear HLS VOD also passed an [independent decode comparison](openspec/changes/implement-m6-hls/evidence.md#local-output-73). Accelerated native GStreamer callback timing is not a real-time device soak. No LAN service was published in these tests.

The [unmodified UxPlay build](openspec/changes/implement-m0-reference/tasks.md#isolated-cli-comparison) was compared for informational switches only. No upstream network parity is established. The tests below describe the original pre-integration snapshot, not the current dependency set or a release candidate.

## Timed native headless output

December 21, 2026, macOS arm64, stable Rust 1.100.1, GStreamer 1.28.10. Run `cargo test --locked --all-features --test av realtime_native_soak -- --ignored --nocapture`. The producer schedules one paired flash and tone per second on a monotonic clock. Both bounded appsinks check bytes and PTS and take separate callback timestamps. Clock sync is off in the appsinks. Discard ten warm-up pairs, then measure 1,800 pairs over 30 minutes. Times below are callback differences, **not** speaker/display synchronization or end-to-end latency.

| Output | Wall time including warm-up | Pairs / missed | Absolute callback difference p95 | Close to both NULL |
| --- | --- | --- | --- | --- |
| Fixture PCM source plus GstVideo, f1edd3a | 1810.01 s | 1800 / 0 | 30.625 µs | 354.959 µs |
| GstAudio and GstVideo, 19e8a3b adapters with 295d583 paired trial | 1810.02 s | 1800 / 0 | 29.041 µs | 1.159166 ms |

Each enqueue checked one PCM packet / 4 bytes (limit 3 / 12) and one RGBA frame / 8 bytes (limit 2 / 16). These are sparse test markers, not sustained HD playback. Both runs passed the 80 ms and 2 s thresholds. See the separate [impaired replay](openspec/changes/implement-m5-video/evidence.md#paired-native-impairment-replay). This does not certify device output, simultaneous network A/V or a native YouTube sender.

## Sequential audio

The macOS arm64 debug build (stable Rust, debug symbols disabled) passed `python3 scripts/soak_ingress.py`. One daemon accepted 100 sequential clear L16 publishers. Each reset to sequence 1 and timestamp 1 with a distinct SSRC and sample marker. Exact output: 400 bytes in order. Maximum TEARDOWN request to socket EOF was 0.172 ms. The listener handles the publishers synchronously, with no session threads. The process exited successfully after the last session. This does not exercise real devices or simultaneous publishers.

Daemon RSS in KiB at cycles 10 through 100, sampled before teardown: 4656, 4720, 4720, 4720, 4752, 4752, 4768, 4768, 4768, 4768. Growth was 112 KiB from first to last, then flat for the final four samples. This is not proof of leak freedom.

## Simulated sender and synthetic timing

December 21, 2026 · openplayd `fa1f561dc1994c185ba8fe7ae02d553e5c2b27f4` · macOS 27.3 arm64 · stable Rust 1.100.1 · no backend, plugins or device. Specification-only against the [T7 preflight](openspec/changes/migrate-uxplay-to-rust/testing.md#t7-preflight-only). Both fixtures are generated by the tests, with no randomness or external assets. Reviewer pending.

```sh
cargo test --locked --test soak -- --nocapture --test-threads=1
shasum -a 256 tests/soak/*.rs
# f510d981fb2c0e5658fa0379bbe69b956e6b12341610fa4b8f45b6d6e685ceca  tests/soak/main.rs
# 04bd569bfa4eafca5369ed5d396aead7cc3eb9c0c3492c61bb25fe460ba13a94  tests/soak/sync.rs
```

Five tests passed. Both cases matched the preflight expectations.

| Case | Expected | Observed |
| --- | --- | --- |
| [T7-probe](tests/soak/main.rs) | 100 connections, two ordered OPTIONS replies each, EOF and worker join within 2 s per cycle | 100/100, 200 exact responses, slowest teardown 108.625 µs. Separate injected early disconnect and post-response worker error both rejected. |
| [T7-sync](tests/soak/sync.rs) | After 10 warm-up slots, p95 ≤ 80 ms and no missing pairs across 1,800 scheduled seconds | Synthetic 80 ms boundary accepted, 81 ms rejected. Three missing pairs failed despite 80 ms p95. Empty input failed with 1,800 missed. No media was played. |

Test-process RSS in KiB at cycles 10 through 100, every ten cycles: `2352, 2432, 2464, 2496, 2528, 2528, 2560, 2560, 2560, 2560`. Growth of 208 KiB from first to last sample, flat over the last four. Investigate drift in the integrated daemon separately. This run did not exercise admission permits, session slots or media queues.

## Reference comparison

At the historical preflight revision only:

**Not run.** No unmodified build or reviewed comparison fixtures from #1 were available here for [UxPlay v1.73.7](openspec/changes/migrate-uxplay-to-rust/design.md) (`df67c212a433cf6dda3676dd40c097900d24e645`). No parity or approved difference is recorded.

## YouTube browser relay

[Two real player runs](openspec/changes/qualify-youtube-playback/tasks.md) on macOS arm64 passed pause, seek and resume in anonymous headless Chrome. After conversion, each separate loopback RTSP audio stream matched the sent samples and each video stream matched all 20 decoded frames. This is an opt-in interoperability check. It is **not** a YouTube AirPlay target, native screen mirroring, an audio/video sync test or a physical sender result.

## Physical senders

This table covers `main` only. All rows are unverified. **Blocked** means no complete sender-to-output path is available, not that a device failed. Discovery is opt-in. A [two-host probe](openspec/changes/implement-m2-discovery/evidence.md#two-host-retry-december-29-2026-utc) passed on one LAN; T2 still needs the platform and interface checks. The [probe runs](#temporary-probe-with-a-real-mac) used different code, so they do not change any row. The OS names are targets, not support claims.

| Receiver target / output backend | Sender | Discovery | Authorization | Audio | Mirroring | Pause/resume | Stop | Reconnect | HLS |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| macOS / none | iPhone / iOS | not-run | blocked | blocked | blocked | blocked | blocked | blocked | blocked |
| macOS / none | Mac / macOS | not-run | blocked | blocked | blocked | blocked | blocked | blocked | blocked |
| Linux / none | iPhone / iOS | not-run | blocked | blocked | blocked | blocked | blocked | blocked | blocked |
| Linux / none | Mac / macOS | not-run | blocked | blocked | blocked | blocked | blocked | blocked | blocked |
| Windows / none | iPhone / iOS | not-run | blocked | blocked | blocked | blocked | blocked | blocked | blocked |
| Windows / none | Mac / macOS | not-run | blocked | blocked | blocked | blocked | blocked | blocked | blocked |

Protected playback is excluded for every combination. Recording and X-specific workarounds are deferred. For each future OS/architecture, backend/plugin version and sender model/OS version, add a separate row. Link each tested cell to a sanitized [case record](openspec/changes/migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case). Mark available but untested cells `not-run`. Never infer physical results from synthetic or reference runs.

## Integration needed before promotion

- **#1–#3:** Supply T0 configuration, restart, provenance and reference evidence, T1 transport replay and T2 opt-in discovery/withdrawal evidence. The loopback preflight cannot establish LAN behavior.
- **#4:** Exercise the integrated session registry and stop path for 100 cycles. Require zero panics, deadlocks, leaked slots or unexpected disconnects. Verify zero owned session sockets and live workers within 2 s of every stop. Sample daemon RSS every ten cycles.
- **#5–#6:** Run 30 minutes of clear flash/tone after warm-up on each claimed output path. Capture actual sink presentation pairs, missed markers, and byte and packet counts versus limits at every enqueue. Separate device output from scheduling. Report fixed-seed jitter, 1% loss and 2 s interruption runs separately with recovery time, drops and final state.
- **#7:** Supply T6 local playlist, cancellation and acknowledged control evidence before testing supported HLS cells. Require T0–T6 evidence for every advertised feature and physical results per combination.

## Integration rollback

December 21, 2026, macOS arm64, stable Rust. The merged integration `a14d95e47d91e347cc248d236e23ca58f1c4d1e1` matched the QA-passed tree `3e7a82f`. [PR checks](https://github.com/zexianchoo/openplayd/actions/runs/50873598194) and [post-merge checks](https://github.com/zexianchoo/openplayd/actions/runs/50874113431) both passed Linux, Windows and macOS. These jobs exercise default and discovery profiles, not GStreamer or hardware.

From an isolated, disposable clone only, check out the integration detached, omit all optional modes, run `cargo build --locked --offline` then `python3 scripts/compare_m0.py --default-port`. The default probe passed occupied-port rejection, OPTIONS and same-port restart. Revert the merge with `git revert --no-edit -m 1 HEAD`. In this trial the local-only revert was `805e7b7`. Its tree `5d29b23dd46f52fbf6163932e94234b3acd46ec3` matched parent `a0965b2e6981fc95ca7e452a0818afdd33331e88` exactly (`git diff --exit-code a0965b2 HEAD`). No public branch was reverted.

The restored `cargo test --locked --offline` passed the prior seven tests. Rebuild the old daemon with the same offline flags, run it without arguments, and inspect only the child using `lsof -nP -a -p CHILD_PID -i`. Observed one TCP listener at 127.0.0.1:7000 and no UDP sockets. The local OPTIONS exchange returned exactly 200, CSeq 5, Public OPTIONS and zero body. The restored tree has no registrar. This is a rollback test, not LAN visibility evidence.

See the [integration source inventory](openspec/changes/implement-m7-release/provenance.md) for unresolved packaging checks.

## Source review and rollback

Since [PR #30](https://github.com/zexianchoo/openplayd/pull/30), `src/auth/fairplay/` contains code adapted from a Rust translation of UxPlay's `fairplay_playfair.c`. See its [notice](src/auth/fairplay/NOTICE.md). It needs review before any release.

At the historical preflight revision only:

The [manifest](Cargo.toml) declares GPL-3.0-only and disables publication. The [license](LICENSE) and [upstream credits](README.md) are present. `cargo tree --locked --offline --target all` listed only openplayd 0.1.0. These M7 tests are original Rust using the standard library. No UxPlay source, plugins or media are added. Review the #1 per-file ledger, integrated dependencies, distribution notices and corresponding source against the actual candidate before sign-off.

**Historical probe only, before integration rollback was possible.** `git diff --exit-code 0d8e7d1 -- src/ Cargo.toml Cargo.lock LICENSE tests/control.rs` was clean and `cargo test --locked --test control` passed all six baseline cases. There is no integrated receiver capability or integration commit here to disable and revert. Perform the [rollback rehearsal](MAINTAINING.md#m7-release-checklist-issue-8) on the candidate and record the restored default listener and absence of advertising. Keep tasks 8.1 and 8.2 open.
