# T3 evidence and blockers

[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) · [Parent tasks](../migrate-uxplay-to-rust/tasks.md#4-m3-session-lifecycle) · [T3](../migrate-uxplay-to-rust/testing.md#t3-synthetic-sessions)

2026-12-21, macOS 27.3 arm64, stable Rust 1.100.1. Implementation `c02810ebf675bd99143271916dd34ef9170bacde`. Specification-only, no reference binary or physical sender. The fixtures are inline, deterministic and seedless. Git blob IDs: `4e5453576cd32ef32335667c3c6ca8b878088c28` (state table), `902b62bcf5839d37a28a536892a23ab2027dd531` (session fixtures).

## Implementation baseline

The original seven tests passed. The new integration suite initially failed to compile without the two modules. During implementation, `stale_work_cannot_cross_registry_restart` reproduced a payload reaching a replacement session with the same numeric key and serial. Allocation-specific handles fixed that failure. `cargo test --locked` then passed all 17 tests, including unchanged loopback coverage.

## 4.1 Session transitions

- `cargo test --locked --lib session`: one table passed, covering 91 pairs (7 states × 13 events).
- `cargo test --locked --test sessions`: nine tests passed, including the policy cases below. Two senders retained separate buffers. Old completions were ignored after flush, reconnection and registry restart. Both queue limits rejected excess work without blocking cancellation. Startup EOF, duplicate stops and shutdown hook errors each yielded one ordered teardown per owner.

## 4.2 Authorization boundary

Each [exact fixture command](specs/authorization-boundary/spec.md#requirement-per-session-authorization) passed one test. The pending grant allowed ordered effects. Denial, an expired decision and a deadline tie yielded no output request and one cleanup, without disturbing the other owner. Expiry while paused discarded the pending effect. These are synthetic observations only.

## Repository checks

Strict validation initially rejected standalone fixture sections and then oversized requirement text. With commands in their scenarios, `openspec validate --all --strict --no-interactive` passed all four items. After staging, `python3 scripts/check_agents.py` covered 13 components. `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` passed.

## Integration limits

- [M1 #2](https://github.com/zexianchoo/openplayd/issues/2) is absent here. Connection dispatch, EOF, clock ticks, socket cancellation and worker joins still need a transport adapter. The ordering checks record synthetic phases, not live socket or thread measurements.
- No real provider is enabled or reviewed. Provenance review and a new T3 run are prerequisites for activation. Protected playback is excluded.
- Reference comparison and hardware interoperability were not run. No discovery, device, renderer or playback result is claimed.
