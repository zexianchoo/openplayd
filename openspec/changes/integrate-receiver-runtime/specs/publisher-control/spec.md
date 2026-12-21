## ADDED Requirements

### Requirement: Publisher controls
The opt-in receiver SHALL accept a single unicast interleaved TCP channel pair 0 and 1, reject conflicting SETUP parameters and require the negotiated session identifier on state changes. Verify with `cargo test --locked --test ingress`.

#### Scenario: Pause and resume
- **WHEN** the publisher issues PAUSE while recording, FLUSH while paused and RECORD to resume
- **THEN** pending media is discarded, no payload is allowed while paused and the next timeline starts fresh, even after 20 cycles

#### Scenario: Conflicting transport
- **WHEN** the publisher mixes unicast with multicast, repeats the channel mapping or asks for play mode
- **THEN** SETUP returns 461 and the session emits no payload
