## Why

A TV receiver should remember a trusted phone after a restart, play music without mirroring a screen, show the correct cover, and respond to the sender's volume buttons. A fixed video format also leaves capable displays underused. The [pinned UxPlay baseline](../migrate-uxplay-to-rust/design.md) exposes these choices. This proposal targets those five gaps, not full UxPlay compatibility. AOC Media is an optional extension, not a requirement for standalone receiver parity.

## What Changes

- Add an optional persistent receiver identity and revocable sender registrations. Never restore a live authorization grant.
- Negotiate standalone Apple Lossless (ALAC) and optionally show sender-supplied track details and artwork.
- Apply native AirPlay volume changes to the sending session, not the whole TV.
- Configure display size, refresh, frame rate, orientation, presentation, decoder and sync offset. Qualify HEVC and 4K separately from ordinary H.264.

## Capabilities

### New Capabilities
- `persistent-pairing`: [11.1](specs/persistent-pairing/spec.md), restart and revocation.
- `standalone-alac`: [11.2](specs/standalone-alac/spec.md), independent audio route and sample fidelity.
- `now-playing-artwork`: [11.3](specs/now-playing-artwork/spec.md), track-scoped presentation.
- `sender-volume`: [11.4](specs/sender-volume/spec.md), acknowledged per-session gain and mute.
- `video-profiles`: [11.5](specs/video-profiles/spec.md), negotiated mirror settings and direct video output.

- `receiver-remote`: [11.6](specs/receiver-remote/spec.md), optional AOC Media integration and playback independent of remote availability. See the [architecture and implementation plan](design.md#implementation-plan).

### Modified Capabilities
None in the shipped probe. The new contracts extend opt-in modes only.

## Impact

**Proposed M10, not implemented.** See [parent tasks](../migrate-uxplay-to-rust/tasks.md#11-m10-receiver-parity), [T10](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) and [implementation order](tasks.md). Related issues: [pairing #20](https://github.com/zexianchoo/openplayd/issues/20), [audio #5](https://github.com/zexianchoo/openplayd/issues/5), [output #6](https://github.com/zexianchoo/openplayd/issues/6), [mirroring #21](https://github.com/zexianchoo/openplayd/issues/21) and [release #8](https://github.com/zexianchoo/openplayd/issues/8).

No new default listener, storage, LAN announcement, device action or claim of Apple compatibility. No DRM playback, recording, public control endpoint, iOS release or automatic replacement of UxPlay.
