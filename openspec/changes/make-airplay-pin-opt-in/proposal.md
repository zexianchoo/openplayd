## Why

A living-room receiver should not require a terminal or a new code for every guest. Operators on shared networks need an explicit way to require a PIN.

## What Changes

Propose guest access for explicitly launched AirPlay modes and `--pin` to require verified pairing. **Breaking change** for existing LAN installations; do not ship until guest support passes review and physical tests. Bare `openplayd` stays a local probe.

## Capabilities

### New Capabilities
- `airplay-pin-policy`: Select the PIN policy explicitly.
- `airplay-guest-session`: Isolate guest playback from trusted pairing.

## Impact

M18 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 19](../migrate-uxplay-to-rust/tasks.md) · [T18](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). See [design](design.md) for constraints and rollout.
