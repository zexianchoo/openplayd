## Why

[M9 #21](https://github.com/zexianchoo/openplayd/issues/21) asks whether an iPhone or Mac can mirror its screen and audio to explicitly selected physical outputs. A local RTP publisher, a headless sink and a browser relay cannot establish that. Native pairing and session authorization belong to [M8 #20](https://github.com/zexianchoo/openplayd/issues/20) and are prerequisites, not capabilities supplied by this change.

## What Changes

- Add an opt-in native Screen Mirroring route for supported, authorized clear sessions. Use one bounded A/V owner per grant and stop both outputs on interruption.
- Require independent physical sender runs for each receiver OS and output backend. Keep screen mirroring, direct media playback and browser relay evidence separate.
- Track [parent tasks 10.1 and 10.2](../migrate-uxplay-to-rust/tasks.md), the [migration design](../migrate-uxplay-to-rust/design.md) and [T9 acceptance](../migrate-uxplay-to-rust/testing.md) for [release qualification #8](https://github.com/zexianchoo/openplayd/issues/8).

## Capabilities

### New Capabilities
- `mirror-session`: [10.1](specs/mirror-session/spec.md), native route negotiation, bounded paired output and interruption handling.
- `debian-trial`: [10.3](specs/debian-trial/spec.md), a downloadable Debian 13 build and a start script for a manual trial.
- `mirror-device`: [10.2](specs/mirror-device/spec.md), manual iPhone and Mac verification, physical timing and route-specific evidence.

### Modified Capabilities
None. The current RTSP contract does not change.

## Impact

**Status, December 25, 2026: partly built, short runs with one real Mac.** [PR #30](https://github.com/zexianchoo/openplayd/pull/30) merged the `/fp-setup` replies and the video decryption behind the `mirroring` build feature. The opt-in `--mirror` mode uses them, with sound only if `--sound` is added. One Mac has mirrored its desktop to it, and has sent sound to a test build. See the [evidence](tasks.md#evidence).

The `mirroring` feature adds `chacha20poly1305` and `rusty_aac` as optional dependencies and turns on the provider's `mirror` feature. It adds no listener, device action or support claim. The remaining work touches opt-in discovery, session admission, media adaptation and output selection. Default loopback behavior stays unchanged. Protected playback, pairing implementation and direct YouTube playback are out of scope. The [FairPlay setup and key unwrap](design.md#fairplay-setup-and-mirror-keys) is in scope for screen mirroring only.
