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

2026-12-28, issues #8, #20 and #21: `python3 -B -m scripts.e2e.reference` checks the local pinned inventory, not a running reference. `python3 -B -m unittest scripts.e2e.test_reference` passed four synthetic controls, including removed mappings, changed observed frame count, wrong pin and unmatched settings. See [record format](../../../../../scripts/e2e/README.md). No paired service or device observation was collected. Full upstream comparison remains open.

`python3 -B -m scripts.e2e.reference --audit macos pairs.json` checks an archived platform snapshot without starting a receiver. On 2026-12-28 an empty array exited 1 and identified 76 not-run cases. Five synthetic reference tests passed, including a complete synthetic Linux snapshot, an omission, a changed exit, duplicate case and mixed binaries. This checks file comparison, not baseline execution or platform support.
