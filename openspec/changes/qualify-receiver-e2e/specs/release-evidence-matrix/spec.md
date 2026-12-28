## ADDED Requirements

### Requirement: Gate support on reproducible evidence
The release matrix SHALL distinguish each build, platform, backend, sender and route. It SHALL retain failures, distinguish missing evidence from passing results and require applicable lower-tier checks, comparison, lifecycle soak, timing soak and physical evidence before declaring support.

#### Scenario: Complete evidence
- **WHEN** a claimed configuration finishes the required qualification stages
- **THEN** a reviewer can reproduce its settings and verify marker counts, timing, teardown, resource trends and rollback from sanitized records

#### Scenario: Invalid promotion
- **WHEN** only a build, a subset of routes, an interrupted run or results from another configuration are present
- **THEN** the missing cells stay unqualified and neither full parity nor unsupported capabilities are claimed

#### Scenario: Soak regression
- **WHEN** a session leaks, a clean marker is missed or the timing budget is exceeded
- **THEN** the affected configuration fails even if a short run or subsequent retry succeeds

#### Verification
For [16.5](../../tasks.md), follow [soaks and release evidence](../../runbook.md#soaks-and-release-evidence). Test the evidence gate with a missing row, mismatched build, failed cleanup and invalid timing capture before accepting reports.
