## ADDED Requirements

### Requirement: Play bounded whole segments
The relay SHALL use a library cipher on bounded whole segments and return only validated transport bytes under local names.

#### Scenario: Accepted input
- **WHEN** an authorized segment arrives with a valid key
- **THEN** the decoded markers and sound match the generated clear source, including after seeks

#### Scenario: Refusal or cancellation
- **WHEN** padding, packet framing or the key response is invalid
- **THEN** the relay supplies no bytes for that segment and exposes no secret in the error

Verification: `cargo test --locked --features direct encrypted_hls` using generated loopback inputs. Expect the outcomes above; this does not qualify physical senders.
