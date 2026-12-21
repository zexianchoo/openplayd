## Context

[Issue #5](https://github.com/zexianchoo/openplayd/issues/5) covers [M4](../migrate-uxplay-to-rust/tasks.md#5-m4-audio) in the [migration source map](../migrate-uxplay-to-rust/design.md#source-map-and-order). This records the design implemented in `dba7e2f`. The two tasks share a stream but have different observations: queue state and playout time for 5.1, delivered frames and byte totals for 5.2.

## Goals / Non-Goals

Make [T4](../migrate-uxplay-to-rust/testing.md#t4-headless-audio) repeatable with synthetic PCM and deterministic clock ticks. No wire parsing, sender connection, authorization, decoding, protected playback, real-time scheduling or device output is part of this change.

## Decisions

- **5.1:** `Audio` takes an injected `Clock` and already separated `RtpPacket` fields. `Jitter` orders by wrapping distance from the next expected sequence, not numeric order. Positive packet and byte budgets bound stored payloads. In-order input bypasses the pending queue so a full window can make progress.
- **Deadlines:** arrival time determines expiry, not the RTP timestamp. A poll or current-generation push releases through the furthest expired packet and then drains contiguous packets. Expiry precedes admission to make deadline ties deterministic.
- **Playout:** `Timeline` converts ordered 32-bit timestamp deltas using integer division with a carried remainder. The first sample anchors receiver time. Flush discards the queue and timeline and advances the generation before further input.
- **5.2:** `AudioSink::write` consumes an owned `AudioFrame` synchronously. The test trace observes frame contents before forwarding to `NullSink`, which counts and discards them. A successful push can mean buffered input, not a write.

## Risks / Trade-offs

Half-range jumps cannot distinguish wrap from a restart. Reject ambiguous input rather than guessing a new anchor. Large discontinuities require an explicit flush. No background timer runs, so a caller that stops polling can delay loss recovery. A null write does not prove audible output.

## Migration Plan

Run `cargo test --locked --test audio` from the repository root. [M3 #4](https://github.com/zexianchoo/openplayd/issues/4) must supply authorized stream ownership, ingress generation tags, polling, serialized resets and teardown before integration. Keep the library path disconnected from the daemon. Reverting this documentation change does not alter the listener or stored data.
