## ADDED Requirements

### Requirement: Integrated validation
The migration SHALL qualify the combined build separately from individual branch reports and preserve the default probe.

#### Scenario: Rollback
- **WHEN** the operator omits all optional modes and starts the receiver
- **THEN** the listener binds only loopback and passes the T0 and T1 checks

#### Scenario: Missing evidence
- **WHEN** no physical sender or second LAN host has completed a test
- **THEN** the compatibility report does not label that path verified
