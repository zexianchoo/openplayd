## Why

[Issue #1](https://github.com/zexianchoo/openplayd/issues/1) needs separate acceptance criteria for each [M0 task](../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration). A working local restart does not establish that an upstream build was tested. This backfill makes that distinction explicit for the implementation at `84ef6f8` and evidence at `ca4d52e`.

## What Changes

- Tie the pinned source responsibilities, comparison inputs and local process contract to individual specifications.
- Track each result and blocker in [tasks.md](tasks.md) against the [T0 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix).

## Capabilities

### New Capabilities
- `source-map`: task 1.1, frozen upstream revision and Rust ownership.
- `reference-comparison`: task 1.2, provenance, build evidence and synthetic comparisons.
- `startup-diagnostics`: task 1.3, local configuration, safe logs and restart behavior.

### Modified Capabilities
None. The [RTSP wire contract](../../specs/rtsp-control/spec.md) is unchanged.

## Impact

Documentation and acceptance tracking only. No new runtime behavior, dependencies, public listener, discovery, playback or hardware claims.
