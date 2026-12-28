## ADDED Requirements

### Requirement: Compare observable behavior to a fixed baseline
Qualification SHALL map stable upstream options, defaults and implicit sender behavior to versioned comparison cases. It SHALL compare the unmodified pinned release and candidate separately under equivalent conditions and identify intentional differences without counting them as matches.

#### Scenario: Matched inputs
- **WHEN** both receivers run the same authorized fixture with equivalent settings
- **THEN** the report compares discovery, decisions, selected streams, output and cleanup using declared tolerances, not internal implementation details

#### Scenario: Incomplete coverage
- **WHEN** a supported option or implicit route lacks a case, a dependency is absent or the baseline changes
- **THEN** the gap is named and the affected claim remains open until a matching comparison is recorded

#### Verification
For [16.3](../../tasks.md), follow [reference comparison](../../runbook.md#reference-comparison). Omit one mapping and change a known output to prove that neither omission nor divergence can pass.
