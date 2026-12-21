## 7. M6 HLS

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) · [Parent checklist](../migrate-uxplay-to-rust/tasks.md#7-m6-hls) · [T6](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Fixture results](evidence.md)

- [x] 7.1 Implement [playlist lifecycle](specs/playlist-lifecycle/spec.md) per session with selection and cancellation. `6690788` added the store and controller. `9771e1c` passed four parser/store tests and the four focused lifecycle replays.
- [x] 7.2 Implement [playback commands](specs/playback-commands/spec.md) and pass T6 locally. `6690788` passed the first four loopback cases. `9771e1c` passed all six T6 cases and the four focused command replays.

## Integration blockers

- [#4](https://github.com/zexianchoo/openplayd/issues/4): No authorized session owner, completion routing or shutdown coordination in this worktree.
- [#6](https://github.com/zexianchoo/openplayd/issues/6): No output backend to acknowledge commands or surface real sink errors. The tests use a synchronous fake.

These checkmarks cover the isolated tasks only. Reference comparison, hardware verification and daemon integration are not complete.
