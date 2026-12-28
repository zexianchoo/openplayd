## ADDED Requirements

### Requirement: Only an authorized replacement can take output
The receiver SHALL hold the current owner by default and provide explicit takeover policy equivalent to -nohold for an eligible new sender. It SHALL isolate all routes by owner and generation and SHALL NOT let unauthenticated attempts, probes or rejected setups interrupt playback.

#### Scenario: Exclusive session
- **WHEN** sender B attempts to play while A owns a mirrored, music or direct stream and takeover is off
- **THEN** B is refused as busy, A keeps playing and B may retry after A stops

#### Scenario: Authorized takeover
- **WHEN** takeover is enabled, B has a valid grant and requests an available format while A is active
- **THEN** the receiver cancels A exactly once and releases its session resources within two seconds before starting B. Queued commands or samples from A cannot reach B

#### Scenario: Failed or competing requests
- **WHEN** B is denied or invalid, or two eligible contenders arrive concurrently
- **THEN** a denied attempt leaves A intact and valid attempts are serialized with at most one active owner. If teardown fails, no second output starts and the failure is surfaced

#### Verification
For [14.2](../../tasks.md) use distinct numbered clips from two authenticated loopback senders. Race commands with disconnect and delayed decode completion. Inspect sink markers and worker counts. Repeat with two authorized physical senders on the pinned reference and candidate, checking exclusive and takeover modes for no overlapping output.
