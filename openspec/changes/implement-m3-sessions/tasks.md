# M3 implementation tasks

[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) · [Parent tasks](../migrate-uxplay-to-rust/tasks.md#4-m3-session-lifecycle) · [T3](../migrate-uxplay-to-rust/testing.md#t3-synthetic-sessions) · [Evidence and blockers](evidence.md)

## 4. Session lifecycle

- [x] 4.1 Implement [session-transitions](specs/session-transitions/spec.md): typed events, transition table, bounded registry and shutdown coordinator. Verify all state/event pairs with `cargo test --locked --lib session` and teardown and isolation with `cargo test --locked --test sessions`.
- [x] 4.2 Implement [authorization-boundary](specs/authorization-boundary/spec.md): nonblocking policy and denial fixtures. Verify the three [synthetic test commands](specs/authorization-boundary/spec.md#requirement-per-session-authorization) for grants, denial, timeout and expiry.

## Integration blockers

- Resolved: the registry was wired to transport in [#18](https://github.com/zexianchoo/openplayd/pull/18), after [#2](https://github.com/zexianchoo/openplayd/issues/2).
- Resolved for opt-in builds: [#23](https://github.com/zexianchoo/openplayd/pull/23) added a [reviewed pairing provider](../implement-m8-pairing/provider-review.md). The default build enables none. Reference and device results remain unverified.
