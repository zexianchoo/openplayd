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
