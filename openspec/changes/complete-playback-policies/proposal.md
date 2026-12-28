## Why

A decoder that plays a clip is not enough. UxPlay lets the operator select HLS playback and language, recover a receiver left behind by a lost sender, and choose what happens to a desktop window. These are separate from whether the transport works.

## What Changes

Add reusable playback policies to the Rust library with explicit CLI selection. Preserve existing direct-source limits, authentication, opt-in discovery and headless operation. Keep session liveness separate from a slow media origin.

## Capabilities

### New Capabilities
- `direct-hls-selection`: 14.1, opt-in player and language selection.
- `sender-ownership`: 14.2, exclusive ownership and authorized handover.
- `feedback-recovery`: 14.3, feedback expiry and reconnect.
- `desktop-lifecycle`: 14.4, retained windows and screensaver policy.

## Impact

[Parent M13 and T13](tasks.md). Related: [sessions #4](https://github.com/zexianchoo/openplayd/issues/4), [video #6](https://github.com/zexianchoo/openplayd/issues/6), [HLS #7](https://github.com/zexianchoo/openplayd/issues/7) and [mirroring #21](https://github.com/zexianchoo/openplayd/issues/21). See [local implementation evidence and remaining gates](evidence.md). No default network or desktop action.
