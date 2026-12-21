## ADDED Requirements

### Requirement: Traceable migration evidence
Each migrated responsibility SHALL have a source revision, Rust destination, license review and repeatable acceptance case. Reference comparisons SHALL identify intentional differences.

#### Scenario: Changed response
- **WHEN** a normalized result differs from the pinned reference
- **THEN** the comparison fails until resolved or a reviewed exception records rationale and a regression test

### Requirement: Distinct compatibility levels
Release reports SHALL distinguish simulated tests, reference comparisons and physical sender results for each claimed receiver and backend.

#### Scenario: Missing physical sender
- **WHEN** only a synthetic provider and null renderer passed
- **THEN** the report marks physical playback unverified and does not claim device support

### Requirement: Reproducible failure handling
The test suite SHALL exercise interrupted streams, bounded queues and repeated teardown using repeatable inputs.

#### Scenario: Lost packet
- **WHEN** a packet misses its virtual-clock deadline
- **THEN** the test verifies that playout advances without duplicate delivery or an indefinite wait
