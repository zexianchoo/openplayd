## ADDED Requirements

### Requirement: Bounded service shutdown
The listener SHALL own at most 32 active connection workers, cancel outstanding I/O and join the workers on both requested and error exits.

#### Scenario: Stop with idle peers
- **WHEN** shutdown is requested while clients have not closed their sockets
- **THEN** the admission loop returns only after its server-side sockets have been closed and its workers joined

### Requirement: Integrated validation
The migration SHALL qualify the combined build separately from individual branch reports and preserve the default probe.

#### Scenario: Rollback
- **WHEN** the operator omits all optional modes and starts the receiver
- **THEN** the listener binds only loopback and passes the T0 and T1 checks

#### Scenario: Missing evidence
- **WHEN** no physical sender or second LAN host has completed a test
- **THEN** the compatibility report does not label that path verified
