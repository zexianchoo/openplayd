## M17 Session-bound HLS access

[release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 18](../migrate-uxplay-to-rust/tasks.md) · [T17](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 18.1 [Restrict key requests](specs/hls-key-transport/spec.md)
- [x] 18.2 [Isolate playback generations](specs/hls-key-lifetime/spec.md)

## Evidence

2026-12-28 · macOS arm64, Rust 1.100.1, FFmpeg 8.0. T17 passed offline.

- `cargo test --locked --features direct --lib direct::fetch` checked opaque signed queries, status and body limits (exactly 16 key bytes), refused redirects, denied destinations, a trickling key and cancellation. `cargo test --locked --features direct encrypted_hls` checked fresh authorization after seeks, generation isolation and local-only decoder names.
- `cargo test --locked --features direct --test direct encrypted_hls` passed 5/5. Replacing a video after the origin revoked access caused a new request and refusal without stale output. Stopping during a blocked key request released the output in under two seconds and allowed replay. A separate process with Trace logging refused playback before contacting the origin.
- Fixtures used synthetic signed queries and explicitly permitted numeric loopback sockets. No public TLS endpoint, real credentials, physical sender, service compatibility or soak was tested.
