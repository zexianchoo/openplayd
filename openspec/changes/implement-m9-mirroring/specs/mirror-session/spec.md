## ADDED Requirements

### Requirement: Explicit native mirror admission
The receiver SHALL negotiate only an explicitly enabled native Screen Mirroring route for supported clear media with a current M8 grant bound to the requesting session. It SHALL require operator-selected display and audio outputs and SHALL NOT substitute a default device, relay or protected playback path.

#### Scenario: Supported selection
- **WHEN** an authorized sender requests the supported route with valid media parameters and both selected outputs are available
- **THEN** one paired owner starts both outputs for that session and reports success only after both acknowledge startup

#### Scenario: Disabled or unavailable route
- **WHEN** opt-in, the M8 provider, a supported media path or either selected endpoint is missing
- **THEN** the receiver omits the mirror capability and refuses an attempted start without opening a renderer

#### Scenario: Invalid authorization or unsupported input
- **WHEN** a request lacks a grant, uses another session's grant, exceeds negotiation limits or requests unsupported or protected media
- **THEN** the request fails without media allocation, output or fallback and leaves unrelated sessions unaffected

### Requirement: Confined FairPlay setup and mirror keys
The receiver SHALL use FairPlay only to answer `/fp-setup` and unwrap the session key of an authorized screen-mirroring session. It SHALL NOT expose that route or its feature bit outside opt-in mirroring mode, or write handshake or key material to diagnostics.

#### Scenario: Authorized mirroring session
- **WHEN** a sender holding a current M8 grant completes `/fp-setup` and starts a screen stream without a wrapped key
- **THEN** the stream key is derived from that connection's pairing secret and stream ID, and is discarded when the session ends

#### Scenario: Frame fails authentication
- **WHEN** a video frame does not authenticate with its header and expected frame count
- **THEN** the stream stops and none of that frame reaches a decoder

#### Scenario: Wrapped key
- **WHEN** the session `SETUP` carries a wrapped key
- **THEN** it is unwrapped for that connection only if the unwrap is built in, and otherwise the request fails without allocating media

#### Scenario: Missing grant, wrong order or malformed message
- **WHEN** `/fp-setup` arrives without a grant, a wrapped key arrives before the handshake, or a message has the wrong length, version or mode
- **THEN** the request fails without allocating media and no key material appears in logs or replies

#### Scenario: Mirroring not enabled
- **WHEN** the receiver runs the default probe or pairing-only native mode
- **THEN** it does not advertise FairPlay authentication and refuses `/fp-setup`

### Requirement: Bounded synchronized delivery and shutdown
Each mirror session SHALL use one monotonic A/V clock, generation-tagged samples and byte and count limits for incomplete and queued media. It SHALL keep cancellation independent of capacity and release both outputs on terminal failure.

#### Scenario: Orientation change and loss recovery
- **WHEN** the sender changes orientation or dimensions, then loses a video frame
- **THEN** the new format precedes its pixels, stale samples cannot cross the reset and dependent video waits for the next supported sync frame without resetting the audio clock independently

#### Scenario: Interruption under pressure
- **WHEN** an output stalls at capacity and the grant expires, the connection ends, a deadline expires or stop is requested twice
- **THEN** neither budget is exceeded, cancellation discards pending media, both outputs stop and the owner releases workers, sockets and its registry slot once

#### Scenario: Partial startup or runtime failure
- **WHEN** the second output fails to start or a running sink reports an error
- **THEN** the session surfaces failure, tears down both paths and cannot resume with the prior grant or generation

#### Scenario: Offline contract replay
- **WHEN** a contributor runs the proposed `cargo test --locked --test mirror_session` with synthetic decisions, owned clear fragments, a deterministic clock and fault-injecting sinks
- **THEN** ordered output, zero unauthorized allocations, queue peaks, stale drops and single teardown are asserted without LAN or device access

The target is planned, not available evidence. [Task 10.1](../../tasks.md) · [#21](https://github.com/zexianchoo/openplayd/issues/21) · [T9](../../../migrate-uxplay-to-rust/testing.md).
