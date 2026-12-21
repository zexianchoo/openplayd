## Why

[Issue #5](https://github.com/zexianchoo/openplayd/issues/5) needs distinct acceptance criteria for [M4 tasks 5.1 and 5.2](../migrate-uxplay-to-rust/tasks.md#5-m4-audio). The [T4 gate](../migrate-uxplay-to-rust/testing.md#t4-headless-audio) tests a headless library, not playback on a receiver.

## What Changes

Specify the existing isolated audio path, including how to distinguish packet admission from delivery. Tie each task to reproducible success and failure cases in [the local checklist](tasks.md).

## Capabilities

### New Capabilities
- `audio-clock-reordering`: 5.1, virtual time, bounded RTP ordering, loss deadlines and generation reset.
- `audio-null-output`: 5.2, owned synthetic frames and observable null-sink delivery.

### Modified Capabilities
None. No changes to the RTSP contract or advertised capabilities.

## Impact

Backfills contracts for `src/media/` and `tests/audio.rs` without introducing runtime changes or dependencies. The daemon stays a loopback probe. Session integration depends on [#4](https://github.com/zexianchoo/openplayd/issues/4).
