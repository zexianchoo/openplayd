# M3 session design

## Context

[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) implements [tasks 4.1 and 4.2](../migrate-uxplay-to-rust/tasks.md#4-m3-session-lifecycle) against [T3](../migrate-uxplay-to-rust/testing.md#t3-synthetic-sessions). The [source map](../migrate-uxplay-to-rust/design.md#source-map-and-order) identifies responsibilities only. The modules and synthetic fixtures are original GPL-3.0-only Rust with no adapted upstream code or new dependency.

## Goals / Non-Goals

Serialize a bounded set of owners and isolate pending work. Do not add wire methods, credentials, custom cryptography, protected playback, discovery or rendering. OPTIONS stays outside the model.

## Decisions

- **4.1 Ownership.** A mutable registry serializes events without a global lock. Connection keys can be reused, so each admission creates a distinct handle. Tickets retain that identity and the flush generation, not the owner's buffers. Capture the ticket before dispatch. A registry-local serial alone failed the restart regression.
- **4.1 Effects.** Validate the state/event pair before enqueueing. Commit the transition only if its effect fits. Limit each queue to 16 effects and 16 KiB of payload. Flush replaces pending work with a reset to the desired state. These are internal requests, not playback acknowledgments or RTSP body allowances.
- **4.1 Cleanup.** Stop and EOF bypass the queue. Discard pending work, cancel readers, unblock writes, stop output, then join workers before removing the owner. Attempt all phases even on error. Explicit shutdown reports the first failure. Drop is a fallback.
- **4.2 Policy.** Each owner has one nonblocking provider. Drive `advance_to` with monotonic elapsed time before dispatch and while idle. After `Authorize`, check timeout before polling. Only an unexpired grant can reach Ready. Denial, timeout and expiry all use the same teardown path. Policy results are not public commands.

## Risks / Trade-offs

An adapter that fails to advance time would not enforce expiry. A blocking provider or shutdown hook could delay other sessions. T3 tests the model with synthetic decisions and recorded phases, not real-time behavior. Review provider provenance and rerun T3 before enabling any real implementation.

## Migration Plan

[M1 #2](https://github.com/zexianchoo/openplayd/issues/2) is absent here. After integration, bind admitted connections to handles, drive deadlines, route EOF and cancellation, and provide socket and worker shutdown hooks. Roll back by removing the adapter and rerunning the loopback suite. No persistent state changes.
