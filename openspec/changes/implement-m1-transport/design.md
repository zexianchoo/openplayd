## Context

This change documents the implementation for [issue #2](https://github.com/zexianchoo/openplayd/issues/2) against the [migration source map](../migrate-uxplay-to-rust/design.md#source-map-and-order). Keep `openplayd::serve(TcpStream)` as the boundary with the listener. The local [T1 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) must run without a receiver, reference build or LAN.

## Goals / Non-Goals

Make framing, dispatch and policy independently verifiable. Do not add HTTP handlers, session state, body buffering, discovery or rendering. A policy proposal is not a wire change.

## Decisions

1. **Bound consumption, not TCP packets.** The [bounded reader](specs/bounded-reader/spec.md) applies `take` to a buffered stream for each header. Read-ahead stays available for the next request. A deadline resets per header, not per refill. Synthetic chunks exercise the same loop without relying on socket write boundaries. Binary field reads use checked slices, not native pointer casts.
2. **Dispatch only a validated frame.** [Transport dispatch](specs/transport-dispatch/spec.md) borrows the method, target and CSeq from one frame until its reply is written. Check CSeq numerically but echo its digits. Keep protocol errors terminal and distinguish them from unsupported bodyless methods, which do not end the connection.
3. **Validate framing before selecting a handler.** The [body policy](specs/body-policy/spec.md) applies to every method. Skipping a declared payload or scanning for another terminator could reinterpret body bytes as a request. Close instead.

## Risks / Trade-offs

Deterministic chunks cover segmentation, not OS socket behavior. Pair replay with ephemeral loopback tests. Source inspection identifies expected differences but cannot approve them or prove interoperability.

## Migration Plan

Track each [parent task](../migrate-uxplay-to-rust/tasks.md#2-m1-transport) with its own [checks and limitations](evidence.md). Integrate M0 first, then run T0 and T1 together and compare only valid synthetic probes with the pinned reference. This backfill changes no runtime behavior. Reverting the documentation does not require a data migration.
