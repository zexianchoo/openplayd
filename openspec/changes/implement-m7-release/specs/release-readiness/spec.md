## ADDED Requirements

### Requirement: Development prereleases
A maintainer MAY publish a 0.x GitHub prerelease under the [development checklist](../../../../../MAINTAINING.md#development-prereleases-0x) without the production soak, physical matrix or service rollback rehearsal. It SHALL be marked as a prerelease, not Latest, and describe the unstable status, changes, tested scope, limitations, trial steps and return path. It SHALL NOT certify support or close #8.

#### Scenario: Tested source without physical qualification
- **WHEN** the unused tag, manifest, receiver lock entries and executable version agree, CI, strict OpenSpec and CLI and consumer smoke tests pass for the candidate, and the source archive passes distribution review
- **THEN** the maintainer may publish that exact source revision as a development prerelease, record its public tag and commit, and explicitly identify untested hardware

#### Scenario: Unverified download
- **WHEN** a binary lacks a target smoke test, SHA-256, matching source, build flags or review of shipped dependencies and notices
- **THEN** omit that binary; an independently verified source preview remains eligible

#### Scenario: Unverified source
- **WHEN** required checks are pending or failed, the version or revision differs, or source provenance, privacy or distribution checks are unresolved
- **THEN** keep the release in draft and report the gap; never retarget an existing public tag

### Requirement: Candidate provenance

For stable promotion under [issue #8](https://github.com/zexianchoo/openplayd/issues/8) [task 8.2](../../../migrate-uxplay-to-rust/tasks.md#8-m7-release), the reviewer SHALL attach a per-file provenance audit to the candidate PR and review dependency, binding and plugin licenses separately.

#### Scenario: Local inventory
- **WHEN** the reviewer runs `cargo tree --locked --offline --target all` from the repository root
- **THEN** each dependency must match a reviewed ledger entry, and the inventory alone does not establish distribution compliance

#### Scenario: Adaptation traced
- **WHEN** the ledger matches the adapted file's source URL, revision, path, copyright, license, retained notices and dated changes
- **THEN** the reviewer records the verified entry against the candidate revision

#### Scenario: Origin unresolved
- **WHEN** a file lacks attribution or a component license remains unreviewed
- **THEN** the reviewer blocks the affected distribution and identifies the gap

### Requirement: Distribution notices and source

The reviewer SHALL inspect the actual distribution for credits, GPL-3.0-only license text, required notices, matching corresponding source and build instructions.

#### Scenario: Distribution matches candidate
- **WHEN** the contents pass inspection and the reviewer follows the README successfully from a fresh checkout
- **THEN** the reviewer records the verified version, commit and build result

#### Scenario: Distribution fails inspection
- **WHEN** a required item is missing or mismatched, or the package includes private fixtures, secrets or protected playback components
- **THEN** the affected distribution remains blocked until a corrected package passes review

### Requirement: Rehearsed rollback

For stable promotion the reviewer SHALL use a disposable local candidate checkout, disable the advertised capability, revert its integration commit and rerun the previous fixture set.

#### Scenario: Previous behavior restored
- **WHEN** fixtures pass and default startup binds only to loopback, advertises nothing and answers OPTIONS successfully
- **THEN** the reviewer records both revisions, OS, commands and outcomes and includes tested rollback steps in the release notes

#### Scenario: Baseline only
- **WHEN** `cargo test --locked --test control` passes without a candidate revert or any restoration check is missing or fails
- **THEN** rollback remains unverified and stable promotion is blocked

### Requirement: Evidence before promotion

Before claiming supported features or publishing a stable receiver release, maintainers SHALL complete the [release checklist](../../../../../MAINTAINING.md#m7-release-checklist-issue-8) and publish the candidate [compatibility report](../../../../../COMPATIBILITY.md), separating simulated, pinned-reference and physical results.

#### Scenario: Candidate eligible for promotion
- **WHEN** issues #1 through #7 are integrated, stable Rust checks pass on Linux, macOS and Windows, strict OpenSpec validation passes and all reviews and rollback checks pass
- **THEN** only claims backed by T0 through T6, integrated [T7](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix) and separate sanitized iPhone and Mac evidence per advertised OS and backend are eligible for promotion

#### Scenario: Local preflight only
- **WHEN** local control and preflight tests pass but integrated or required device evidence is missing
- **THEN** maintainers keep #8 open and block stable promotion until unsupported claims are removed, corresponding capabilities are disabled and the remaining claims pass reassessment
