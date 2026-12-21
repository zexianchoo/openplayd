## Context

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) covers [parent tasks 7.1 and 7.2](../migrate-uxplay-to-rust/tasks.md#7-m6-hls). The [source map](../migrate-uxplay-to-rust/design.md#source-map-and-order) and [T6 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) define the scope.

## Goals / Non-Goals

Exercise session-local HLS control with deterministic, owned fixtures. Do not add a daemon media route, a session registry, a renderer or a general-purpose HLS client.

## Decisions

The M6 row maps responsibilities only. `src/playback/` and the T6 fixtures are original GPL-3.0-only work, not translations of the three listed headers or sources. No upstream code, media, credentials or new dependencies are included.

- `PlaylistStore::parse` takes up to eight explicitly labelled media playlists. The first label is the default. Labels are case-insensitive ASCII tokens of at most 32 bytes with optional hyphen-separated parts. A replacement must contain the selected language. An invalid edit leaves the old selection and read intact.
- `playlist.rs` accepts a finite fixture subset: `#EXTM3U`, optional version 3, target duration, positive `#EXTINF` durations with at most three fractional digits and empty titles, flat local names, then `#EXT-X-ENDLIST`. Limits are 64 KiB and 512 entries per playlist, 128 bytes per name. Reject unknown tags, URLs and paths. No master playlist parsing, external fetching, live reload or protected media handling.
- One `PlaybackController` owns one outstanding segment read of at most 1 MiB. Seek resolves a segment and offset. Each attempt has a fresh opaque ID. Missing or timed-out reads get at most two immediate retries. Empty or oversized responses fail without retry. New seeks, track changes, replacements and stop cancel the previous read. The source must release it synchronously and report timeouts. Queued stale results cannot start retries or reach output.
- A seek starts work, but only `Completion::Applied` confirms it. The output adapter must acknowledge application of seek, rate (paused, normal or double) and stop before the snapshot changes. Failed stop still blocks new work and can be retried. Drop is a fallback for explicit stop.

## Integration and rollback

`PlaybackSessions` uses the M3 `Registry` for authorization, monotonic deadlines, generation tickets and teardown. The caller drives `advance_to` before dispatch and during idle periods. Start builds output only after a grant. A valid seek consumes the Flush reset ticket before starting its read. The caller returns that ticket with each attempt ID, including retries. The owner checks both without copying segment data into the M3 control queue. An acknowledged pause cancels the in-flight read.

The registry shutdown hook cancels reads and then stops and removes the controller. There are no independent writers or workers. An output refusal is reported once and does not retain the slot. The M5 video backend is not an HLS output adapter. No listener, RTSP dispatch or advertised capabilities change. To roll back this integration, remove the sessions adapter and registry tests. There is no persistent state to migrate.
