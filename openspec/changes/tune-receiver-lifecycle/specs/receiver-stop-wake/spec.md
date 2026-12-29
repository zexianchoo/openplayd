## ADDED Requirements

### Requirement: Wake idle receiver admission on stop
A stop request SHALL wake the Unix listener without connecting a synthetic sender or consuming an admission slot.

#### Scenario: Expected behavior
- **WHEN** an idle receiver, a receiver with a partial peer or a finite listener stops
- **THEN** release the listener after cleanup, allow same-port restart, preserve counts and report only real connections

#### Scenario: Refusal or regression
- **WHEN** shutdown exceeds its budget
- **THEN** retain cleanup ownership and permit a later wait; do not announce successful termination

Verification: Follow the [T20 evidence and reproduction steps](../../tasks.md).
