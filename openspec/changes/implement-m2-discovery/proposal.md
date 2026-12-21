## Why

[Issue #3](https://github.com/zexianchoo/openplayd/issues/3) implements [M2 task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery). A queued DNS-SD command is not proof of registration, and local registration is not proof of peer visibility. [T2](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) needs a repeatable offline gate and a separate second-host record.

## What Changes

- Add an opt-in Rust library adapter and listener owner. Exercise failures and teardown with synthetic interface data and a fake registrar, without starting multicast in CI.
- Map the [discovery checklist](../add-receiver-discovery/tasks.md) to acceptance cases. Keep [receiver-discovery](../add-receiver-discovery/specs/receiver-discovery/spec.md) as the service contract.
- Connect the combined [#2](https://github.com/zexianchoo/openplayd/issues/2) transport to the listener with explicit feature and runtime opt-in. Do not infer device support from offline tests.

## Capabilities

### New Capabilities
- `discovery-acceptance`: evidence and failure criteria for discovery task 3.1.

### Modified Capabilities
None. The default RTSP contract is unchanged.

## Impact

The optional `discovery` feature adds `if-addrs` and `mdns-sd`. Both daemon builds use `ctrlc` and exercise the executable on loopback. The LAN path exposes unauthenticated control traffic and is for trusted test networks only.
