## Why

[M9 #21](https://github.com/zexianchoo/openplayd/issues/21) asks whether an iPhone or Mac can mirror its screen and audio to explicitly selected physical outputs. A local RTP publisher, a headless sink and a browser relay cannot establish that. Native pairing and session authorization belong to [M8 #20](https://github.com/zexianchoo/openplayd/issues/20) and are prerequisites, not capabilities supplied by this proposal.

## What Changes

- Propose an opt-in native Screen Mirroring route for supported, authorized clear sessions. Use one bounded A/V owner per grant and stop both outputs on interruption.
- Require independent physical sender runs for each receiver OS and output backend. Keep screen mirroring, direct media playback and browser relay evidence separate.
- Track [parent tasks 10.1 and 10.2](../migrate-uxplay-to-rust/tasks.md), the [migration design](../migrate-uxplay-to-rust/design.md) and [T9 acceptance](../migrate-uxplay-to-rust/testing.md) for [release qualification #8](https://github.com/zexianchoo/openplayd/issues/8).

## Capabilities

### New Capabilities
- `mirror-session`: [10.1](specs/mirror-session/spec.md), native route negotiation, bounded paired output and interruption handling.
- `mirror-device`: [10.2](specs/mirror-device/spec.md), manual iPhone and Mac verification, physical timing and route-specific evidence.

### Modified Capabilities
None. This is a proposal, not a change to the current RTSP contract.

## Impact

Future implementation would touch opt-in discovery, session admission, media adaptation and output selection. This change adds no listener, device action, dependency or support claim. Default loopback behavior stays unchanged. Protected playback, pairing implementation and direct YouTube playback are out of scope. The [FairPlay setup and key unwrap](design.md#fairplay-setup-and-mirror-keys) is in scope for screen mirroring only.
