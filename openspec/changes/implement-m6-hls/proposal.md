## Why

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) needs repeatable coverage of delayed reads, playlist replacement and output failure before a sender or renderer is available. This change scopes [parent tasks 7.1 and 7.2](../migrate-uxplay-to-rust/tasks.md#7-m6-hls) to the [T6 fixture gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix).

## What Changes

- Own bounded language-labelled playlists and a single cancellable request per controller, bound to the M3 Registry lifecycle.
- Commit playback state on output acknowledgement and reject stale responses.
- Exercise the contracts with local synthetic manifests, segment markers and an output test double.
- Add exclusive `--hls PATH` output for an operator-selected clear, finite VOD. Compare both decoded tracks to a separately generated source.

## Capabilities

### New Capabilities
- `playlist-lifecycle`: Task 7.1, session-local playlist selection, replacement, request bounds and cancellation.
- `playback-commands`: Task 7.2, acknowledged seek, rate and stop with stale completion handling.
- `local-hls-output`: Task 7.3, bounded local MPEG-TS output without URI fetching.

### Modified Capabilities
None. The current RTSP probe remains bodyless and advertises only OPTIONS.

## Impact

Adds a library module, fixtures, headless tests and a separate CLI mode. [Integration](design.md#integration-and-rollback) uses #4 with a local-only policy and a byte writer, not native HLS playback. [Evidence](evidence.md) covers synthetic and generated local inputs only.
