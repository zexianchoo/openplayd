## Why

[Issue #2](https://github.com/zexianchoo/openplayd/issues/2) needs independently testable contracts for [migration tasks 2.1–2.3](../migrate-uxplay-to-rust/tasks.md#2-m1-transport). A successful TCP probe alone cannot show that arbitrary read boundaries are safe or that an invalid request prevents later dispatch.

## What Changes

Backfill the M1 implementation with one specification per task. Tie each to the [T1 wire gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix), [local checklist](tasks.md) and [results](evidence.md). Record a future body policy without enabling it.

## Capabilities

### New Capabilities

- `bounded-reader`: 2.1 checked binary reads, injectable input and a per-header byte and time budget.
- `transport-dispatch`: 2.2 typed RTSP parsing, ordered replies and termination on invalid requests.
- `body-policy`: 2.3 enforce the zero-body rule and define the review gate for any future exception.

### Modified Capabilities

None. The [existing RTSP wire contract](../../specs/rtsp-control/spec.md) remains in force.

## Impact

Documents `src/wire.rs`, `src/transport/`, `src/control/` and their synthetic and loopback checks. No listener, dependency, advertising or playback changes. Integration with M0 and reference execution remain separate from local acceptance.
