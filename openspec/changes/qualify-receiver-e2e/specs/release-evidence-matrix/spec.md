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

The CLI and consumer each require their own `clear-smoke` record in addition to native route evidence. The checker rejects a missing or substituted binary, dropped case, stale fixture or unrecognized plant. Rechecking the seven recorded CLI observations from the [short functional run](../receiver-path-e2e/spec.md) passed. No release evidence is inferred from these controls.

2026-12-28: A failing regression showed that a different reference executable at the same source revision could be spliced into a claim. Each claim now fixes the baseline executable, build manifest and comparison sender independently of the physical sender. `python3 -B -m unittest discover -s scripts/e2e -t .` passed all 20 checks, including changed reference digest, build and sender. The checker CLI accepted a synthetic complete 20-cell mirror plan and rejected a missing row.

For [16.5](../../tasks.md), follow [soaks and release evidence](../../runbook.md#soaks-and-release-evidence). Test the evidence gate with a missing row, mismatched build, failed cleanup and invalid timing capture before accepting reports.

2026-12-28, issue #8: `python3 -B -m unittest scripts.e2e.test_release` exercises synthetic claims, missing and changed artifacts, mixed builds, retries, invalid capture, teardown, p95, marker loss, rollback and route substitution. [Evidence checker](../../../../../scripts/e2e/README.md): `python3 -B -m scripts.e2e.release claim.json --attempts attempts.json --artifacts reports` requires matching attempts for each generated cell. This is structural and measurement validation, not independent authentication. Timed matrices, real soaks, device results and reviewed compatibility publication remain open.
