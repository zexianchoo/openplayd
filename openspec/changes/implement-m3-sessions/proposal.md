# M3 session lifecycle

## Why

[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) needs a testable lifecycle before transport or media workers can own resources. A slow authorization result or delayed completion must not affect a replacement sender.

## What Changes

- Serialize lifecycle commands and bound each owner's effects. Make cleanup independent of queue capacity.
- Require a live authorization grant before accepting a start. Test denial, timeout and expiry with synthetic policies and explicit clock ticks.

## Capabilities

### New Capabilities

- `session-transitions`: [4.1](specs/session-transitions/spec.md) covers transitions, registry isolation, generation changes and shutdown.
- `authorization-boundary`: [4.2](specs/authorization-boundary/spec.md) covers nonblocking decisions, deadlines and denial without output.

### Modified Capabilities

None. The [RTSP contract](../../specs/rtsp-control/spec.md) stays bodyless and local.

## Impact

The library exports `src/session/` and `src/auth/`. No new dependency, listener, wire method, real provider or playback path is introduced. The [parent tasks](../migrate-uxplay-to-rust/tasks.md#4-m3-session-lifecycle) are verified by [T3](../migrate-uxplay-to-rust/testing.md#t3-synthetic-sessions) separately from transport and hardware.
