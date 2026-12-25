## Why

[M3](../implement-m3-sessions/tasks.md) can enforce a grant but cannot pair an iPhone or Mac. [Issue #20](https://github.com/zexianchoo/openplayd/issues/20) makes native AirPlay pairing a prerequisite for native mirroring, not an inference from a passing policy test.

## What Changes

- Add an opt-in receiver path that binds one reviewed provider to one session. Keep the default probe and local publisher independent.
- Require separate evidence for cancellation, first pairing, rejection, disconnect and reconnect from real senders. Pairing alone does not qualify a media route.

## Capabilities

### New Capabilities
- `pairing-provider`: bounded native admission and session-scoped authorization.
- `pairing-device`: physical sender acceptance and negative cases.

### Modified Capabilities
None. The [probe contract](../../specs/rtsp-control/spec.md) stays unchanged.

## Impact

The code touches `auth`, `session`, `control`, `transport`, `discovery` and configuration. [Task 9.1](tasks.md#task-91-simulated-only) is merged. It adds the pinned `cidermill-airplay` provider behind the `pairing` build feature. `--native` also needs the `discovery` feature and advertises on the interface the operator selects. The default build and default probe are unchanged. Physical sender acceptance, task 9.2, is still open.
