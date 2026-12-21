# T6 isolated HLS replay

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) · [Tasks 7.1 and 7.2](tasks.md) · [T6 acceptance matrix](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

**Regression baseline.** At `0d8e7d1` all seven existing tests passed. The first `cargo test --locked --test hls` failed to import `openplayd::playback` (E0432). At `6690788` four loopback scenarios passed. The new oversized-source test then failed to compile without `FetchError::TooLarge` (E0599). The final implementation accepts that early failure without retrying or requiring the oversized body.

**Simulated, issue #7, 2026-12-21.** Tested `9771e1c3be95705a524d6d0e27beda0b3d2354fd` on macOS 27.3 arm64, stable Rust 1.100.1. `cargo test --locked --test hls` passed 6/6 and `cargo test --locked --lib playback::` passed 4/4. No mismatch against the fixture assertions.

[T6 manifests](../../../tests/fixtures/hls/t6/) and [test driver](../../../tests/hls.rs) are synthetic, project-owned GPL-3.0-only inputs. SHA-256 of `en.m3u8`, `fr.m3u8`, `fr-replaced.m3u8` concatenated in that order with LF endings: `eb4961c1edb9473af935bee742c3ddfa50f131316399aa98debed76175311656`. The server binds `127.0.0.1:0` and returns marker bytes rather than encoded media. The test thread holds replies until the scripted step, with no sleeps or random seed.

Task 7.1 replay: `cargo test --locked --test hls -- language_change sessions_and_invalid latest_seek invalid_segment` passed 4/4 selected cases.

Task 7.2 replay: `cargo test --locked --test hls -- latest_seek failed_output missing_segment sessions_and_invalid` passed 4/4 selected cases. The task filters overlap.

| Case | Expected and observed |
|---|---|
| Delayed seek and replacement | Only the 1,750 ms seek reached output at offset 250 ms. French stayed selected and the replacement served `new.ts`. |
| Missing segment and stop | Three 404s returned explicit exhaustion. A second seek stopped during its retry. The peer saw EOF, request count stayed at five and output stopped once. |
| Output refusal | Rejected rate, seek and stop left the acknowledged snapshot unchanged. Admission stayed closed until and after successful stop. |
| Two owners | Foreign results and invalid edits did not displace the other owner's read. Dropping the first owner closed its socket. |
| Cancellation | Language change and explicit cancellation closed reads. An injected timeout retried with a fresh ID. Late events issued no requests. |
| Bounds | Empty and oversized segments never reached output. Exactly 1 MiB was accepted. Unit tests checked manifest limits, labels, invalid tags and exact time boundaries. |

**Repository checks.** `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` passed. `cargo test --locked` passed 17/17 including the existing RTSP tests. With new files staged, `python3 scripts/check_agents.py` covered 13 components. Strict OpenSpec initially rejected text outside the delta and then overly long requirements. After separating verification steps from the requirements, `openspec validate --all --strict --no-interactive` passed 4/4.

**Reference: not run.** Specification-only controller replay, no comparable sender or UxPlay run. **Hardware: not run.** No sender, decoder, native plugins or real output. See the [M6 fixture boundary](design.md#integration-and-rollback). This evidence does not establish daemon playback or interoperability.

## M3 Registry replay

2026-12-21, `followup/m6` from `f3f08dd`, macOS 27.3 arm64, stable Rust 1.100.1. The same loopback manifests and marker bytes above ran through the real M3 `Registry` with synthetic policy decisions, explicit clock ticks and a fake command sink. No network routes were added.

`cargo test --locked --test hls registry::` initially failed to import the session adapter. A subsequent regression exposed two stop attempts after output refusal. After limiting Drop to controllers not already closing, all four cases passed:

- Pending and denied owners never built output. A refused pause left M3 streaming. A paused owner expired at its deadline.
- Expiry closed only the French reader. Reusing its connection key did not revive its ticket. The English session committed its own segment.
- A superseding seek closed the old socket. Mismatched ticket and request pairs were stale. Only the new French segment reached output at offset 500 ms. Stop during a replacement playlist's 404 retry closed the socket with four total segment requests.
- One refused stop returned a shutdown error. Both sockets reached EOF, both registry slots were released and neither output was stopped twice.

`cargo test --locked --test hls` passed 10/10. `cargo test --locked` passed 66/66 with default features. Formatting, locked binary build, strict all-target Clippy, repository map (37 components) and strict OpenSpec validation (12/12) passed. No native HLS backend, physical sender or reference comparison was exercised.

## Local output 7.3

2026-12-21, `followup/hls-output` based on `79430de`, macOS 27.3 arm64, Rust 1.100.1, FFmpeg 8.0. The unmodified executable rejected the new success case with its usage message. `cargo test --locked --test hls_cli` now passes 4/4 groups: ordered and repeated names, exclusive arguments and unsupported playlists, bounded clear packets and regular files, and Unix symlink refusals. A missing second segment failed after exactly the first 188-byte test packet. Bad tags including KEY and nonlocal names produced no output.

`cargo build --locked --bin openplayd` then `python3 scripts/check_hls.py` generated an independent three-second H.264/AAC transport stream (160×96 at 24 fps, 659 Hz tone at 48 kHz). FFmpeg remuxed it without re-encoding to version 3 VOD. The executable emitted all three segments in order, exactly 90,804 TS bytes. Independent FFmpeg decodes of the original and output matched byte for byte: 1,658,880 YUV420p bytes and 290,816 signed 16-bit PCM bytes. The generated files are temporary and not committed.

`cargo fmt --check`, locked binary build, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (87 passed), staged map check (44 components) and strict OpenSpec validation (13 passed) succeeded. Linux, Windows, hardware, player UI and UxPlay comparison were not tested. This verifies only the [trusted local profile](design.md#local-output-73), not live or protected playback.
