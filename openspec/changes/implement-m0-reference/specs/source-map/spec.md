## ADDED Requirements

### Requirement: Frozen M0 source ownership
The [source map](../../../migrate-uxplay-to-rust/design.md#source-map-and-order) SHALL identify FDH2/UxPlay v1.73.7 at `df67c212a433cf6dda3676dd40c097900d24e645`, assign every M0 responsibility to a Rust destination and identify T0 as its gate. The [ledger](../../../migrate-uxplay-to-rust/reference.md#m0-provenance-ledger) SHALL identify companion headers individually and distinguish source review from code adaptation.

#### Scenario: Trace a responsibility at the frozen revision
- **WHEN** a contributor follows the M0 row to its ledger entries
- **THEN** `uxplay.cpp` maps to startup, configuration and reporting in `src/main.rs`, `src/config.rs` and `src/diagnostics.rs`
- **AND** `lib/logger.c` and `lib/logger.h` map to diagnostics, while `lib/global.h` maps to configuration without enabling a receiver identity
- **AND** all four links resolve under the pinned revision, not a moving branch

#### Scenario: Drift or missing ownership
- **WHEN** a source link names another revision, a companion header has no entry or a claimed Rust destination is absent
- **THEN** review fails task 1.1 and the frozen comparison baseline stays unchanged
- **AND** a revision change requires separate review with before and after results, not an automatic tag refresh

#### Scenario: Verify the pinned map from the repository root
- **WHEN** the revision and destination checks below are run for task 1.1
- **THEN** the reported commit matches every ledger URL and each named Rust file is tracked

[Issue #1](https://github.com/zexianchoo/openplayd/issues/1) · [Parent 1.1](../../../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration) · [T0](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

```sh
gh api repos/FDH2/UxPlay/commits/v1.73.7 --jq .sha
git ls-files --error-unmatch src/main.rs src/config.rs src/diagnostics.rs
```

For a read-only provenance review, compare the returned SHA with the map and every file URL in the ledger. Expect the exact pin above and three tracked paths. Treat a mismatched SHA or a missing path as a failure even if the loopback tests pass. The tag lookup is not part of offline daemon tests.
