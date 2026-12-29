## ADDED Requirements

### Requirement: Rank measured issues and recheck each fix
Receiver tuning SHALL use a repeatable end-to-end comparison with a ranked record of observed costs, failures and remaining uncertainty.

#### Scenario: Expected behavior
- **WHEN** baseline and candidate are tested under the same generated load
- **THEN** compare at least three trials per build, report sample sizes, median and tail, CPU or resource costs and exact integrity controls

#### Scenario: Refusal or regression
- **WHEN** a fault is missed, a peer survives stop, a marker changes or the claimed benefit cannot be reproduced
- **THEN** withhold the claim, record the result and investigate before accepting the optimization

Verification: Follow the [T20 evidence and reproduction steps](../../tasks.md).
