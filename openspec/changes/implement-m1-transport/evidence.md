# M1 local evidence

[Issue #2](https://github.com/zexianchoo/openplayd/issues/2) · [Parent tasks](../migrate-uxplay-to-rust/tasks.md#2-m1-transport) · [T1](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

2026-12-21, macOS 27.3 arm64, stable Rust 1.100.1. Runtime code at `6766b80b16f09d7a87f266aab62a37e39b51b281` is unchanged by this backfill. See the [fixture checksums and original results](../migrate-uxplay-to-rust/m1-transport.md#t1-evidence-2026-12-21). Commands run from the repository root using original synthetic inputs, no physical sender or plugins.

## 2.1 Bounded reader

The [four commands](specs/bounded-reader/spec.md#verification) passed: two wire tests and one replay test each for header boundaries, budget exhaustion and partial EOF. Failed reads preserved bytes, complete headers at 16,383 and 16,384 bytes retained the next request, and unterminated input at the limit needed no further read. Timeouts were injected, not measured against a wall clock. No local blocker.

## 2.2 Transport dispatch

The [focused suites](specs/transport-dispatch/spec.md#verification) passed: six deterministic replay tests and seven loopback TCP tests. Whole, split and bytewise probes preserved response order and CSeq text. The bare-LF regression that previously returned two 200 replies now returns a single 400. [Source review](../migrate-uxplay-to-rust/m1-transport.md#source-review-not-differential-replay) documents the narrower OPTIONS advertisement, fixed zero content length and error handling. Runtime comparison is blocked on M0, not marked as a match.

## 2.3 Body policy

The [five focused checks](specs/body-policy/spec.md#verification) passed. The new `proposed_set_parameter_payloads_remain_disabled` loopback case verified that a zero-length SET_PARAMETER gets 501 with only OPTIONS advertised. Declared lengths 1, 4096 and 4097 each got 400. These are rejection checks, not evidence of payload support. The candidate still requires a separate contract change before implementation.

After adding this case, all eight loopback tests passed. Updated [test source](../../../tests/control.rs) SHA-256: `7c20c5b89281af6f140b6bcbd4a77d14f8457fbf80421372de34c5e7b7f68267`. Focused commands overlap across tasks and are not additive.

## Staged verification

`cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` passed. `cargo test --locked` passed 10 unit and 8 loopback tests. The first strict OpenSpec check flagged top-level verification sections that would be lost on archive. After nesting them under requirements and staging the changes, `openspec validate --all --strict --no-interactive` passed all four items and `python3 scripts/check_agents.py` covered 12 components.

## Integration boundary

[M0](https://github.com/zexianchoo/openplayd/issues/1) is absent from this branch. Combined listener/configuration checks and differential replay need its configuration, diagnostics, pinned build and comparison harness. No hardware, UxPlay runtime or cross-platform result is claimed.
