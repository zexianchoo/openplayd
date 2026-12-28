## ADDED Requirements

### Requirement: Select supported encryption
The parser SHALL admit AES-128 identity only by explicit opt-in, apply key changes to following segments and preserve each original IV through seeks.

#### Scenario: Accepted input
- **WHEN** a finite playlist rotates keys and then specifies METHOD=NONE
- **THEN** the selected key and explicit IV or original sequence IV follow each segment and the clear tail needs no key

#### Scenario: Refusal or cancellation
- **WHEN** the feature is off, key attributes are ambiguous or a DRM key format appears
- **THEN** the receiver refuses the list without fetching a key

Verification: `cargo test --locked --features direct --lib direct::playlist` using generated loopback inputs. Expect the outcomes above; this does not qualify physical senders.
