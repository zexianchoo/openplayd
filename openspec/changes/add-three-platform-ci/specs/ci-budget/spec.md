## ADDED Requirements

### Requirement: Limit hosted work
The single Rust workflow SHALL use only three standard hosted jobs per run, ten minutes each, read-only contents access and no publishing. It SHALL run only for PRs targeting main and pushes to main, cancelling superseded runs per ref.

#### Scenario: Eligible event
- **WHEN** a PR targets main or main receives a push
- **THEN** one job each runs on ubuntu-latest, macos-latest and windows-latest, with only Linux running format and the repository map.

#### Scenario: Ineligible work
- **WHEN** a feature branch receives a push or a PR targets another branch
- **THEN** the event starts no run.

#### Scenario: Superseded work
- **WHEN** another run starts for the same workflow and ref
- **THEN** it cancels the older run without affecting other refs.

Verification: parse `.github/workflows/test.yml`, expand the OS matrix and compare event filters and concurrency keys for main, a branch and two PR refs. Expect three jobs, no other triggers and equal keys only for repeated refs. Inspect one PR run without manual dispatch.
