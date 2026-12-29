## M16 Opt-in encrypted HLS playback

[release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 17](../migrate-uxplay-to-rust/tasks.md) · [T16](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 17.1 [Select supported encryption](specs/hls-identity-playlists/spec.md)
- [x] 17.2 [Play bounded whole segments](specs/hls-segment-playback/spec.md)

## Evidence

2026-12-28 · macOS arm64, Rust 1.100.1, FFmpeg 8.0. T16 passed offline.

- `cargo test --locked --features direct --lib direct::playlist` covered opt-in, rotation, explicit and original-sequence IVs, METHOD=NONE and ambiguous tags. `cargo test --locked --features direct encrypted_hls` covered segment validation and relay behavior.
- `cargo test --locked --features direct --test direct encrypted_hls` passed all five paired cases. A simulated sender played clear and independently encrypted versions of six generated MPEG-TS segments. At 1.8 s, then 8.8 s, then 0.8 s, each window matched the clear version’s first 12 video markers and 14,700 mono PCM samples at 44.1 kHz. Both keys were requested. With the feature off or a DRM playlist supplied, no key was requested.
- The broader direct run passed 412 tests (4 ignored) before the last two paired controls were added. The five-case run includes those controls. Default build: 170 passed, 2 ignored. Loopback only; no physical display, Apple device, streaming service or release qualification.
