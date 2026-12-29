## Why

Allow an origin to authorize key access with a signed URL. A playlist is not authority to fetch arbitrary network secrets.

## What Changes

Extend M16 with per-fetch authorization. See the [design](design.md) for limits.

## Capabilities

### New Capabilities
- `hls-key-transport`: Restrict key requests.
- `hls-key-lifetime`: Isolate playback generations.

## Impact

M17 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 18](../migrate-uxplay-to-rust/tasks.md) · [T17](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). Direct receiver only. No new default behavior or device claim.
