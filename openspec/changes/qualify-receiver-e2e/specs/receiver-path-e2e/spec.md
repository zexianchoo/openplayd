## ADDED Requirements

### Requirement: Measure decoded output through both entry points
The offline suite SHALL exercise the library consumer and shipped binary via an external sender, real decoder and isolated selected sinks. It SHALL judge progress from independent frame and audio markers at the output, not acknowledgments or reported position.

#### Scenario: Recovery on generated media
- **WHEN** a final seek supersedes earlier requests during a verified input outage
- **THEN** the selected clip resumes at the last target within the applicable recovery budget, with matching sound and no stale samples

#### Scenario: Unobserved fault
- **WHEN** a stall was requested but the fixture did not withhold the required data
- **THEN** the fault case cannot pass even if playback completes

#### Scenario: Broken detector
- **WHEN** a planted repeated frame, gap, frozen seek or missing sound is not detected, or an intentional pause is called a freeze
- **THEN** the run is invalid and cannot supply passing evidence

#### Scenario: Disabled path
- **WHEN** a sender requests an unavailable route
- **THEN** it is not advertised and the attempt produces neither unintended output nor a session leak

#### Verification
For [16.2](../../tasks.md), follow [offline execution](../../runbook.md#offline-execution) and [measurements](../../runbook.md#measurements). Save first mismatch, timestamps and output counts separately for each driver, format and backend.

2026-12-28, issues #8 and #21: [short sender check](../../../../../scripts/e2e/README.md) on macOS arm64, stable Rust 1.100.1, FFmpeg 8.0, debug CLI built offline at `c120b0d606a093cf8b6ffb700363467aade2972c` (default features, executable SHA-256 `e2332de3f7a89ff90e88d27523569498acbcf969ba70b982ac4c55d20afa2eb6`). The initial launch before build completion was unavailable. First video decode failed without in-band parameter sets. With repeated headers `python3 -B -m scripts.e2e.sender --entry cli` passed seven functional cases: probe stop and same-port restart, disabled profile with no output, 2,048 stereo frames across reconnect, planted silence at 1,024, eight exact decoded pictures, planted repeat and omission at 3. Each receiver exited and its port rebound. `python3 -B -m unittest scripts.e2e.test_sender` passed four controls. Partial evidence only: independent publishers and memory inspection of clear RTP stdout. No timing results on the busy host. Both-entry verification depends on the separate 16.1 consumer. Native playback, real sink and device gates are not covered.

**Paired functional attempts, 2026-12-28.** The API lane ran the archived Python harness `237cebf9d76fcfd0ea2ad031a70d238bf5f3a176` with `--cli` and `--library` selecting its debug, default-feature executables built from `d408b1dea81524b0eaa764ec1a91de14edeaaa7c`, Rust 1.100.1 on macOS arm64. SHA-256: CLI `c0c25a078ff42410d8afb23237c6d2c53106a0b9d335e6e349cc016dee220ba8`, external consumer `fc6f582d524c4898bffaa67ab60142c13795b85c5806d1c16138607017946f7c`.

1. CLI 7/7, consumer 6/7. Consumer clean FFmpeg video failed at the child outcome check before byte counts or exit were retained. A separate repeat of `--entry cli` on the original `c120b0d` build with harness `a52cab4a359f99db7361ff449bfe13de40a97d63` also failed at child outcome on the FFmpeg omission control (6/7).
2. Same API pair, same archived harness with additional failure-only exit and byte logging: 14/14 functional cases passed. Both stopped and rebound every port. Probe and refusal had no output, PCM and silence produced 2,048 stereo frames each, silence first differed at 1,024. Clean, repeat and omission yielded 8/8/7 decoded pictures, first mismatch absent/3/3 respectively. **Retry does not clear the original failure.** No timing inference.

The driver now retains exit and byte counts before checking success and adds `ack-video`, an independent H.264 publisher that waits for the TEARDOWN acknowledgment and EOF. The FFmpeg sender remains mandatory. Six sender tests and the archived-record substitution test passed, including missing reply and extra output controls. No cause of the intermittent failure is assumed.

**Follow-up, 2026-12-28.** The new `ack-video` case at `5e5f73496a4d775ff5a94c3536230b08e95c80af` against the same `c120b0d` CLI passed: explicit TEARDOWN reply and EOF, exit zero, immediate rebind, 2,976 encoded bytes and eight decoded pictures matching the source (fixture SHA-256 `050e49b64d1218c2031148752cffc482ced769a0db18cb3988ef332d973ac08d`). This does not replace the FFmpeg result.

`python3 -B -m unittest discover -s scripts/e2e -t .` passed 23 checks. The `seek-while-starved` evidence gate previously accepted a summary without output observations. It now requires origin withholding, the superseding seek and monotonic output marker traces, and replays the existing continuity detector. Synthetic controls rejected unobserved withholding, premature delivery, stale media, missing sound, a frozen frame and insufficient progress. No actual direct or timed run was performed.

**Paired follow-up, 2026-12-28.** The API lane ran `python3 -B -m scripts.e2e.sender` with the archived `5e5f73496a4d775ff5a94c3536230b08e95c80af` harness against its `bb4c8970572c670f35b2064a57324be2d3cc49f4` debug, default-feature pair on macOS arm64, Rust 1.100.1. Executable SHA-256: CLI `d6475c115cbf15deb6878627c4ad9c4aefa7da89b1ce767384f48c7a158b41ae`, public consumer `9283f2817f255abbd3235d2458d1f5e5341e7dbb40a4d58638525fb657d3480d`. Both sets of JSON lines passed `validate_reports`. **16/16 functional cases passed**, including normal stop (CLI SIGINT, consumer stdin), immediate same-port restart and successful rebind in all eight cases per entry.

| Case, each entry | Exit | Output bytes | Independent observation |
| --- | --- | --- | --- |
| Probe, disabled | 0, 1 | 0, 0 | Only OPTIONS advertised on probe, unavailable video refused by L16 |
| PCM, silence | 0, 0 | 8192, 8192 | 2048 stereo frames each, only the planted input differed from clean at 1024 |
| Acknowledged publisher, FFmpeg publisher | 0, 0 | 2976, 3451 | Eight pictures each with no mismatches |
| FFmpeg repeat, omission | 0, 0 | 3426, 3409 | Eight and seven pictures, planted mismatches at 3 |

The API change submits complete RTSP replies and separately exercises write failure. This run does not establish the sole cause of the earlier intermittent FFmpeg failures. These results are limited to loopback clear RTP, isolated stdout and independent decoding, not native output, timing, reference parity or physical acceptance.
