# M7 evidence and blockers

[Issue #8](https://github.com/zexianchoo/openplayd/issues/8) · [Parent tasks](../migrate-uxplay-to-rust/tasks.md#8-m7-release) · [T7 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

Update each item when evidence changes. A checked subtask is not acceptance of the parent. December 21, 2026 baseline: macOS 27.3 arm64, stable Rust 1.100.1.

**Backfill verification, December 21, 2026:** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` passed (12 tests). Strict OpenSpec initially rejected standalone verification sections and then overlong requirements. After moving commands into scenarios, `openspec validate --all --strict --no-interactive` passed all four items and `python3 scripts/check_agents.py` covered 11 components. These local checks are not T7 acceptance.

## 0.1.1 integration candidate

December 30, 2026 UTC: prepare the 0.1.1 manifest and both dependency locks from `cb60183`. The independent test consumer retains its own package version. The [iPhone trial](../implement-m9-mirroring/tasks.md#iphone-mirror-counters-december-30-2026-utc) used the preceding source tree and a silent output, not a packaged 0.1.1 binary.

For this candidate, check `openplayd --version` against `openplayd 0.1.1`, run the [paired CLI and consumer check](../../../scripts/e2e/README.md#short-external-sender-check-162) and verify the Debian 13 x86-64 artifact's source revision, checksum and headless smoke result. Pin test installs to the reviewed commit and archive digest, not a moving branch. Keep #8 open: these checks do not replace the candidate soak, physical output matrix, provenance and distribution review or rollback rehearsal. Do not publish a tag while those gates remain open.

## First versioned draft

December 29, 2026 UTC: created GitHub release draft `502008774` for `v0.1.0` at `3005720`, prerelease selected. Verified it is unpublished, no assets, no public tag. [Source preflight and probe-only rollback](v0.1.0.md) are **not** release approval. The later metrics and lifecycle changes are outside that tree. Issues #3, #6 and #8 remain open.

Linux [run 52468636770](https://github.com/zexianchoo/openplayd/actions/runs/52468636770) failed in the two-stall origin self-test. A 50 ms delay between HTTP headers and the first throttled write reproduced the same assertion on macOS: the first stall could take effect with zero bytes sent. [PR #58](https://github.com/zexianchoo/openplayd/pull/58) waits for a verified body byte before injecting either stall. Normal and forced-delay checks passed locally and the Linux self-test step passed on the PR. A subsequent build does not change the result for `3005720`. Recheck the exact release target and review distribution notices before tagging.

## Development preview policy

December 30, 2026 UTC: [8.2](specs/release-readiness/spec.md) separates a 0.x GitHub prerelease from stable promotion. Apply the [development checklist](../../../MAINTAINING.md#development-prereleases-0x) to new previews, including candidates first drafted under the stricter policy. Earlier draft decisions record their state at the time, not permanent blockers. No support or hardware gate below is waived.

## 8.1 [Compatibility matrix](specs/compatibility-matrix/spec.md)

The manual headless soak is `cargo test --locked --all-features --test av realtime_native_soak -- --ignored --nocapture` with GStreamer available. It never selects a device. Do not count the accelerated callback check as this measurement. Each scheduled second is a separate monotonic deadline, including ten warm-up seconds before the 1,800 measured pairs. The test checks both queue levels on every enqueue and samples callback times rather than comparing assigned timestamps alone.

- [x] 8.1.1 Run the local preflight (`fa1f561`). `cargo test --locked --test soak -- --nocapture --test-threads=1` passed five tests, including 100 connections and synthetic sync boundary and missing-marker cases. An earlier macOS error setting a timeout after close was resolved by keeping the original read timeout. See [measurements and fixture hashes](../../../COMPATIBILITY.md#simulated-sender-and-synthetic-timing).
- [x] 8.1.2 Record [unsupported combinations](../../../COMPATIBILITY.md#physical-senders) (`5167544`). Six receiver/sender rows, eight blocked feature cells each, no hardware runs. [Reference comparison](../../../COMPATIBILITY.md#reference-comparison) not run.
- [ ] 8.1.3 Collect T0–T6 evidence and integrated T7 results. [100 real loopback sessions](../../../COMPATIBILITY.md#sequential-audio), [two 30-minute headless runs](../../../COMPATIBILITY.md#timed-native-headless-output) and [paired impaired output](../implement-m5-video/evidence.md#paired-native-impairment-replay) passed. The [YouTube browser relay](../qualify-youtube-playback/tasks.md) also passed. Missing T2 second-host and physical T5/T7 evidence prevents promotion. See [integration requirements](../../../COMPATIBILITY.md#integration-needed-before-promotion).
- [ ] 8.1.4 Attach physical results per advertised OS/backend, sender version and feature. Blocked on an integrated candidate and authorized lab runs. No device support claimed.

## 8.2 [Release readiness](specs/release-readiness/spec.md)

- [x] 8.2.1 Document the [release checklist](../../../MAINTAINING.md#m7-release-checklist-issue-8) and [probe-only source review](../../../COMPATIBILITY.md#source-review-and-rollback) (`5167544`). `cargo tree --locked --offline --target all` showed only openplayd. `cargo test --locked --test control` passed all six baseline tests.
- [ ] 8.2.2 Verify the integrated per-file ledger, dependencies, notices and corresponding source. [Per-file inventory](provenance.md) checked against 51 upstream file headers and 81 locked dependency declarations. Packaging, nonstandard notices and native distribution review remain outstanding.
- [x] 8.2.3 Rehearse rollback and attach both revisions and restored-default results. [Disposable clone of the merged receiver](../../../COMPATIBILITY.md#integration-rollback) restored the exact pre-merge tree and loopback-only probe.
- [ ] 8.2.4 Review and publish a candidate-specific compatibility report before promotion. Blocked on 8.1, distribution, review and candidate-specific checks. The [working report](../../../COMPATIBILITY.md) is not release sign-off.

### Native feature prerequisites for 8.1 and 8.2

Require [M8 pairing evidence](../implement-m8-pairing/tasks.md) for native authorization claims. Also require [M9 physical mirroring evidence](../implement-m9-mirroring/tasks.md) for screen mirroring. Keep unavailable combinations blocked and report [direct YouTube playback](../qualify-youtube-playback/tasks.md#2-direct-sender) independently.

The [December 28 checkpoint](../../../COMPATIBILITY.md#local-qualification-december-28-2026) covers both clear loopback executables on `c66348c` and a separate 30-minute GStreamer headless soak with zero missed pairs. The [T2 attempt](../implement-m2-discovery/evidence.md#trusted-lan-attempt-december-28-2026) failed before registration. The [two-host retry](../implement-m2-discovery/evidence.md#two-host-retry-december-29-2026-utc) passed discovery, OPTIONS and withdrawal twice. No Apple or physical output claim advances.
