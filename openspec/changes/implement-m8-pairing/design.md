## Context

The [parent source map](../migrate-uxplay-to-rust/design.md#source-map-and-order) pins UxPlay v1.73.7. Compare the connection lifecycle in `lib/raop_handlers.h` and `lib/pairing.c` with Rust session events. Reuse M3 ownership and deadlines. Do not translate `lib/srp.c`, `lib/crypto.c` or protected playback code.

## Goals / Non-Goals

Support deliberate pairing on a trusted interface for an authorized native sender. Exclude persistent trust in the first version, custom cryptography, protected playback and implicit LAN access. Neither the loopback publication policy nor a synthetic test provider can authorize native traffic.

## Decisions

1. **Review before binding.** Record provider source, version, license, supported sender modes, cancellation, secret storage and logging behavior. Require an established compatible implementation that keeps secrets behind its own API. If unavailable, leave the route off and document the blocker.
2. **Separate ingress.** Specify each allowed request, target, media type, maximum header and body sizes, read deadline and error mapping in a reviewed wire change before accepting payloads. The [M1 proposal](../implement-m1-transport/specs/body-policy/spec.md) does not authorize pairing payloads. Reject ambiguous or oversized lengths before allocating. Limit in-flight attempts to one per admitted owner and respect the listener's admission cap.
3. **Bind to the current attempt.** Give the provider an opaque owner handle and attempt identity. Dispatch nonblocking results through the M3 registry, not directly to a renderer. Check cancellation, deadline and expiry before committing a grant, including during idle periods. Reject stale completions after reconnect even if the connection number repeats. Never log provider payloads or identifying values.
4. **Shut down in order.** Stop admission and withdraw the native advertisement on loss of capability. Cancel pending work, close affected sessions once and discard volatile trust. Require a new authorization decision on reconnect. M9 negotiates media only after authorization.

## Risks / Trade-offs

A provider may not support a sender or may require persistent state. Block that combination instead of substituting a test grant. If a sender offers only a combined pairing and media UI, collect independent confirmation of the authorization result. Mark unobservable results blocked.

## Migration Plan

Run T1/T3 regressions, add failing adapter tests, integrate the reviewed provider behind explicit configuration, then perform T8 with T2 discovery verified. To roll back, disable native admission, withdraw its records, cancel attempts and rerun T0/T1. The loopback daemon must not require the provider to start.
