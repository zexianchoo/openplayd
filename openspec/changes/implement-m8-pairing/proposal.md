## Why

[M3](../implement-m3-sessions/tasks.md) can enforce a grant but cannot pair an iPhone or Mac. [Issue #20](https://github.com/zexianchoo/openplayd/issues/20) makes native AirPlay pairing a prerequisite for native mirroring, not an inference from a passing policy test.

## What Changes

- Plan an opt-in receiver path that binds one reviewed provider to one session. Keep the default probe and local publisher independent.
- Require separate evidence for cancellation, first pairing, rejection, disconnect and reconnect from real senders. Pairing alone does not qualify a media route.

## Capabilities

### New Capabilities
- `pairing-provider`: bounded native admission and session-scoped authorization.
- `pairing-device`: physical sender acceptance and negative cases.

### Modified Capabilities
None. The [probe contract](../../specs/rtsp-control/spec.md) stays unchanged.

## Impact

Future code touches `auth`, `session`, `control`, `transport`, `discovery` and configuration. No SDK, network exposure, credentials or runtime changes are included in this milestone definition.
