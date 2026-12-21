## 1. [Clear ingress](specs/clear-ingress/spec.md)
- [x] 1.1 Wire control to session lifecycle and bounded clear audio and video delivery. Verify sample and decoded-frame fidelity with a separate publisher.

## 2. [Combined qualification](specs/combined-qualification/spec.md)
- [x] 2.1 Check combined features, tests, CLI defaults, shutdown and native CI. Record unsupported cases in COMPATIBILITY.md.

## 3. [Publisher control](specs/publisher-control/spec.md)
- [x] 3.1 Drive pause, resume and flush through the session owner. Reject conflicting transport parameters. Verify repeated transitions and fresh timelines.

## 4. [Sequential PCM](specs/sequential-pcm/spec.md)
- [x] 4.1 Accept a bounded number of consecutive L16 publishers and measure the standalone daemon under T7.

Run `cargo build --locked` then `python3 scripts/soak_ingress.py`. Before the option existed the script failed at startup. Afterward the standalone macOS daemon delivered all 100 ordered markers, with no missed close, in a single process. See [measurements](../../../COMPATIBILITY.md#sequential-audio).

## Progress

PR #18 merged as `a14d95e` after independent QA on `3e7a82f`. All three native runner jobs passed both [before](https://github.com/zexianchoo/openplayd/actions/runs/50873598194) and [after merge](https://github.com/zexianchoo/openplayd/actions/runs/50874113431). [Compatibility and rollback](../../../COMPATIBILITY.md#integration-rollback) qualify this integration only, not T2 device visibility or T7 release.

Combined revision `58213d7` (macOS arm64): 93 default, 104 discovery and 110 all-feature tests passed. One long test excluded by default, run separately. All three Clippy profiles passed. T0, FFmpeg L16/H.264, the 100-session standalone trial (max stop 0.165 ms) and HLS output all passed. `python3 scripts/check_hls.py` produced three ordered segments totaling 90,804 bytes. Decoding both paths matched 1,658,880 YUV and 290,816 PCM bytes. The map covers 45 components. All 13 strict OpenSpec items passed.

Initial integration `f3f08dd`: all original branches combined, default T0 process comparison and discovery-feature test suite passed on macOS. Original milestone evidence reflects the individual branch at the time of measurement.

`cargo test --locked --test ingress` exercises 100 fresh socket sessions and six refusal paths. `python3 scripts/check_ingress.py` matched 176,400 PCM bytes and 864,000 decoded YUV bytes on macOS arm64 with FFmpeg. These are clear local streams, not Apple device trials.

On macOS arm64 the combined build passed 83 default, 94 discovery and 100 all-feature tests, including GStreamer headless callbacks. These are overlapping suites. Formatting and default and all-feature Clippy passed with warnings denied. The stop regression initially timed out: the listener returned with a detached reader. After retaining cancellation sockets and joining workers, `cargo test --locked --bin openplayd stop_cancels_active_reads_before_returning` observed EOF. The 32-client process test, T0 restart and independent FFmpeg comparisons also passed. Hosted results are tracked on the integration PR.

QA at 79430de reproduced silent loss after an audio gap and a successful exit on incomplete H.264. The regression suite also showed a 455 on PAUSE and acceptance of contradictory transport parameters. After the fixes, all seven ingress tests passed, including EOF and TEARDOWN cases, idle audio delivery before EOF, propagated output failure and 20 pause/flush/resume cycles. The independent FFmpeg comparisons still matched.
