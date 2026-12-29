## ADDED Requirements

### Requirement: Finish a publication without an idle tick
After the last accepted packet, the receiver SHALL finish the sink flush and release the publisher without waiting for the next periodic check.

#### Scenario: Expected behavior
- **WHEN** a local L16 publisher sends TEARDOWN and another connects
- **THEN** send the reply, close the first connection, admit the next publisher and deliver both markers exactly once, in order

#### Scenario: Refusal or regression
- **WHEN** the sink blocks, returns an error or the publication worker panics
- **THEN** cancel on shutdown, keep timeout ownership and surface real failures instead of claiming a clean EOF

Verification: Follow the [T20 evidence and reproduction steps](../../tasks.md).
