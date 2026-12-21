## ADDED Requirements

### Requirement: Pinned M0 reference record
For [issue #1](https://github.com/zexianchoo/openplayd/issues/1), [task 1.2](../../../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration), the [reference ledger](../../../migrate-uxplay-to-rust/reference.md) SHALL pin FDH2/UxPlay v1.73.7 at `df67c212a433cf6dda3676dd40c097900d24e645` and distinguish source inspection from measured results.

#### Scenario: Review defaults and provenance
- **WHEN** reviewing the pinned startup defaults
- **THEN** the ledger contrasts configuration precedence, identity, ports, diagnostics and receiver settings with M0 policy
- **AND** each M0 source entry identifies its pinned path, notices, license, review date, reuse status and Rust destination

#### Scenario: A measured reference becomes available
- **WHEN** an authorized isolated environment supplies evidence for an unmodified build at the pin
- **THEN** the record identifies the actual revision, OS and architecture, compiler, effective flags, backend and plugin versions, and sender version if applicable
- **AND** any normalized reference observations are reported separately from specification-only or device results

#### Scenario: External build evidence is unavailable
- **WHEN** the unmodified external reference cannot be built
- **THEN** the record identifies the date, OS, architecture and blockers and marks the build blocked
- **AND** the intended build profile and local replay do not count as measured UxPlay results

### Requirement: Frozen synthetic lifecycle replay
The [runner](../../../../../scripts/compare_m0.py) SHALL compare only local openplayd against the [manifest](../../../../../tests/fixtures/m0/lifecycle/manifest.json) for [T0](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix). The manifest SHALL record the case ID, gate, synthetic provenance, GPL-3.0-only license, sanitized inputs, timing and frozen expectations.

#### Scenario: Lifecycle matches
- **WHEN** the runner sends the single OPTIONS segment at tick zero after each loopback bind
- **THEN** it reports a specification-only match and manifest SHA-256 if invalid arguments and occupied bind exit 1, both responses and diagnostics match, termination succeeds and restart reuses the port

#### Scenario: Frozen response differs
- **WHEN** the status, CSeq or Public header differs from the expected response
- **THEN** the runner exits nonzero, identifies the first failing step and gives a reproduction command without rewriting expectations

#### Scenario: Unexpected child output
- **WHEN** the child echoes the synthetic marker or emits extra diagnostics
- **THEN** replay fails without printing child output, argument values, sender fields or raw errors

#### Scenario: Verify comparison sensitivity without changing the manifest
- **WHEN** the local commands below replay the original case and then replace the expected response in memory
- **THEN** the first replay matches and the altered replay fails at the first response, leaving the tracked fixture unchanged

From the repository root, run the local checks with ephemeral loopback replay only:

```sh
cargo test --locked
cargo build --locked
python3 scripts/compare_m0.py
openspec validate implement-m0-reference --strict --no-interactive
```

Expect `m0/lifecycle T0 specification-only`, the manifest checksum and a match. To check a mismatch without editing the fixture, run this from the root. Expect nonzero exit at `start OPTIONS response` and no raw child output.

```sh
python3 -B -c 'import json, scripts.compare_m0 as m; case = json.loads(m.FIXTURE.read_bytes()); case["expected"]["response"] = "different"; m.cycle(case, False)'
```
