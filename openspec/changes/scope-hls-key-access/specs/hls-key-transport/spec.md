## ADDED Requirements

### Requirement: Restrict key requests
Requests SHALL preserve the exact supplied query, enforce origin and transport checks, and accept only a complete 16-byte key.

#### Scenario: Accepted input
- **WHEN** the approved server returns the authorized key
- **THEN** the current segment can be processed without sharing the key with FFmpeg

#### Scenario: Refusal or cancellation
- **WHEN** access expires, redirects, or returns too few or too many bytes
- **THEN** the request fails without forwarding a credential or delivering that segment

Verification: `cargo test --locked --features direct --lib direct::fetch` using generated loopback inputs. Expect the outcomes above; this does not qualify physical senders.
