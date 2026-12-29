## ADDED Requirements

### Requirement: Isolate playback generations
The receiver SHALL scope key use to the active fetch and discard stale work when ownership or decoder generation changes.

#### Scenario: Accepted input
- **WHEN** a seek crosses rotation in either direction
- **THEN** the relay requests the corresponding key again without depending on prior key state

#### Scenario: Refusal or cancellation
- **WHEN** playback stops or is replaced while a key is pending
- **THEN** old completion cannot feed or fail the new player and a new authorized video can start

Verification: `cargo test --locked --features direct encrypted_hls` using generated loopback inputs. Expect the outcomes above; this does not qualify physical senders.
