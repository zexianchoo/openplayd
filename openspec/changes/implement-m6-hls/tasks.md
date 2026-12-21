## 7. M6 HLS

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) · [Parent checklist](../migrate-uxplay-to-rust/tasks.md#7-m6-hls) · [T6](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Fixture results](evidence.md)

- [x] 7.1 Implement [playlist lifecycle](specs/playlist-lifecycle/spec.md) per session with selection and cancellation. `6690788` added the store and controller. `9771e1c` passed four parser/store tests and the four focused lifecycle replays.
- [x] 7.2 Implement [playback commands](specs/playback-commands/spec.md) and pass T6 locally. `6690788` passed the first four loopback cases. `9771e1c` passed all six T6 cases and the four focused command replays.
- [x] 7.3 Add [local clear HLS output](specs/local-hls-output/spec.md) through the M3/M6 owner. [Four CLI tests and the FFmpeg comparison](evidence.md#local-output-73) passed on macOS.

## M3 integration follow-up

- [x] Exercise 7.1 with authorized Registry owners, expiry and connection reuse on the combined `f3f08dd` baseline.
- [x] Exercise 7.2 with generation-bound seeks, rate changes and ordered shutdown. [Registry replay](evidence.md#m3-registry-replay) passed 4/4.

## Integration blockers

- [#6](https://github.com/zexianchoo/openplayd/issues/6): The video backend does not implement the HLS command adapter. The tests use a synchronous fake.

These checkmarks cover library integration and local file output only. UxPlay comparison, hardware verification and network HLS playback are not complete.
