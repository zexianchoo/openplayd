## ADDED Requirements

### Requirement: Candidate provenance

For [issue #8](https://github.com/zexianchoo/openplayd/issues/8) [task 8.2](../../../migrate-uxplay-to-rust/tasks.md#8-m7-release), the reviewer SHALL attach a per-file provenance audit to the candidate PR and review dependency, binding and plugin licenses separately.

#### Scenario: Local inventory
- **WHEN** the reviewer runs `cargo tree --locked --offline --target all` from the repository root
- **THEN** each dependency must match a reviewed ledger entry, and the inventory alone does not establish distribution compliance

#### Scenario: Adaptation traced
- **WHEN** the ledger matches the adapted file's source URL, revision, path, copyright, license, retained notices and dated changes
- **THEN** the reviewer records the verified entry against the candidate revision

#### Scenario: Origin unresolved
- **WHEN** a file lacks attribution or a component license remains unreviewed
- **THEN** the reviewer blocks release and identifies the gap

### Requirement: Distribution notices and source

The reviewer SHALL inspect the actual distribution for credits, GPL-3.0-only license text, required notices, matching corresponding source and build instructions.

#### Scenario: Distribution matches candidate
- **WHEN** the contents pass inspection and the reviewer follows the README successfully from a fresh checkout
- **THEN** the reviewer records the verified version, commit and build result

#### Scenario: Distribution fails inspection
- **WHEN** a required item is missing or mismatched, or the package includes private fixtures, secrets or protected playback components
- **THEN** release remains blocked until a corrected distribution passes review

### Requirement: Rehearsed rollback

The reviewer SHALL use a disposable local candidate checkout, disable the advertised capability, revert its integration commit and rerun the previous fixture set.

#### Scenario: Previous behavior restored
- **WHEN** fixtures pass and default startup binds only to loopback, advertises nothing and answers OPTIONS successfully
- **THEN** the reviewer records both revisions, OS, commands and outcomes and includes tested rollback steps in the release notes

#### Scenario: Baseline only
- **WHEN** `cargo test --locked --test control` passes without a candidate revert or any restoration check is missing or fails
- **THEN** rollback remains unverified and release is blocked

### Requirement: Evidence before promotion

Before promoting a feature or tagging a receiver release, maintainers SHALL complete the [release checklist](../../../../../MAINTAINING.md#m7-release-checklist-issue-8) and publish the candidate [compatibility report](../../../../../COMPATIBILITY.md), separating simulated, pinned-reference and physical results.

#### Scenario: Candidate eligible for promotion
- **WHEN** issues #1 through #7 are integrated, stable Rust checks pass on Linux, macOS and Windows, strict OpenSpec validation passes and all reviews and rollback checks pass
- **THEN** only claims backed by T0 through T6, integrated [T7](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix) and separate sanitized iPhone and Mac evidence per advertised OS and backend are eligible for promotion

#### Scenario: Local preflight only
- **WHEN** local control and preflight tests pass but integrated or required device evidence is missing
- **THEN** maintainers keep #8 open and block release until unsupported claims are removed, corresponding capabilities are disabled and the remaining claims pass reassessment
