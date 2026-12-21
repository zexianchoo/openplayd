## Why

The eight migration branches build separately but cannot demonstrate an end-to-end receiver until their contracts are exercised together. Preserve the default probe and provide a real, explicitly enabled clear media path.

## What Changes

- Integrate [M0–M7](../migrate-uxplay-to-rust/tasks.md) in one build with optional discovery and native output features.
- Provide a single-client loopback mode for sending clear L16 audio or H.264 from an independent RTSP publisher to stdout. No credentials, encrypted streams, custom pairing, remote URLs or automatic playback. This mode does not implement Apple's proprietary mirroring protocol.

## Capabilities

### New Capabilities
- `clear-ingress`: bounded control, session and media delivery for a loopback publisher.
- `combined-qualification`: integrated verification, rollout and accurate compatibility reporting.

## Impact

The ordinary OPTIONS listener stays bodyless. The separate receive mode handles one ANNOUNCE body and interleaved RTP per client. An explicit bounded L16 session count allows consecutive publishers without concurrent access or a persistent global timeline. Neither mode accepts protected playback. No release is implied by merging the integration.
