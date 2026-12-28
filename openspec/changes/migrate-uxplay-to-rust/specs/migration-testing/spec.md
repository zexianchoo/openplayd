## ADDED Requirements

### Requirement: Complete upstream coverage
The project SHALL track each supported feature of the pinned stable UxPlay release, including platform-specific and optional functionality. A feature SHALL NOT be counted as matched solely because its configuration is accepted or a nearby capability works.

#### Scenario: Verify a release claim
- **WHEN** a feature is proposed for the compatibility report
- **THEN** its entry identifies the reference behavior, tested library and CLI paths, platform, backend, comparison result and any missing device evidence

#### Scenario: Missing or changed upstream behavior
- **WHEN** a feature has no equivalent, lacks required evidence or changes during a reference update
- **THEN** the inventory records an open gap until requalified and the project does not claim complete parity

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
