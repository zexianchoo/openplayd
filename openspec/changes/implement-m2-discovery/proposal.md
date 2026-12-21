## Why

[Issue #3](https://github.com/zexianchoo/openplayd/issues/3) implements [M2 task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery). A queued DNS-SD command is not proof of registration, and local registration is not proof of peer visibility. [T2](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) needs a repeatable offline gate and a separate second-host record.

## What Changes

- Add an opt-in Rust library adapter and listener owner. Exercise failures and teardown with synthetic interface data and a fake registrar, without starting multicast in CI.
- Map the [discovery checklist](../add-receiver-discovery/tasks.md) to acceptance cases. Keep [receiver-discovery](../add-receiver-discovery/specs/receiver-discovery/spec.md) as the service contract.
- Defer daemon wiring until [#2](https://github.com/zexianchoo/openplayd/issues/2) lands. Do not enable LAN mode in the current binary or infer device support from the offline tests.

## Capabilities

### New Capabilities
- `discovery-acceptance`: evidence and failure criteria for discovery task 3.1.

### Modified Capabilities
None. The default RTSP contract is unchanged.

## Impact

The optional `discovery` feature adds `if-addrs` and `mdns-sd`. CI exercises the library on the Rust matrix. The proposed network path exposes unauthenticated control traffic and is for trusted test networks only.
