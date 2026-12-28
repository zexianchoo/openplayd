## ADDED Requirements

### Requirement: Limit hosted work
The single Rust workflow SHALL use only three standard hosted jobs per run, ten minutes each, read-only contents access and no publishing. The Linux job MAY upload one trial build as a workflow artifact that expires after 30 days. It SHALL run only for PRs targeting main or `m9/**` and pushes to main, cancelling superseded runs per ref.

#### Scenario: Eligible event
- **WHEN** a PR targets main or `m9/**`, or main receives a push
- **THEN** one job each runs on ubuntu-latest, macos-latest and windows-latest, with only Linux running format, the repository map and the Debian 13 build.

#### Scenario: Ineligible work
- **WHEN** a feature branch receives a push or a PR targets another branch
- **THEN** the event starts no run.

#### Scenario: Superseded work
- **WHEN** another run starts for the same workflow and ref
- **THEN** it cancels the older run without affecting other refs.

#### Scenario: The runner package mirror is too slow
- **WHEN** the Linux runner cannot fetch FFmpeg or its package lists within the download budget
- **THEN** CI makes one bounded attempt using the signed Ubuntu archive without changing the runner's sources
- **AND** both attempts failing stops the job before playback tests or upload. Installation and tests are not retried.

#### Scenario: Debian preparation fails
- **WHEN** either the Debian test image or the release binary fails to build in the Linux job
- **THEN** the job reports a failure after waiting for both, without packaging or uploading the trial
- **AND** even when both builds succeed, the network-isolated bundle check must pass before upload.

Verification: parse `.github/workflows/test.yml`, expand the OS matrix and compare event filters and concurrency keys for main, a branch and two PR refs. Expect three jobs, no other triggers and equal keys only for repeated refs. Inspect one PR run without manual dispatch.
