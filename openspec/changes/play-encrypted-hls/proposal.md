## Why

Play authorized, complete AES-128 HLS videos without exposing keys or remote playlists to FFmpeg.

## What Changes

Use `--hls-aes128` after the bind address or `Hls::with_aes128` under `direct`. See the [design](design.md) for limits.

## Capabilities

### New Capabilities
- `hls-identity-playlists`: Select supported encryption.
- `hls-segment-playback`: Play bounded whole segments.

## Impact

M16 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 17](../migrate-uxplay-to-rust/tasks.md) · [T16](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). Direct receiver only. No new default behavior or device claim.
