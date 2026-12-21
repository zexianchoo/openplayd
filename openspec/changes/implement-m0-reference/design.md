## Context

The integrated CLI accepts standalone -h/--help and -v/--version before creating any listener. These match the role of the measured upstream flags, not its output or unsupported switches. Inspect arguments once and reject mixed operations.

This change records the M0 implementation for [issue #1](https://github.com/zexianchoo/openplayd/issues/1). The [parent checklist](../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration) tracks milestones. The [T0 matrix](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) defines local acceptance.

## Goals / Non-Goals

Give each task an independently verifiable contract. Keep the baseline, measurements and implementation in their existing locations. Do not reproduce UxPlay inside openplayd or expand the probe beyond M0.

## Decisions

| Task | Contract | Evidence and verification |
|---|---|---|
| 1.1 | [Source map](specs/source-map/spec.md) | Compare the [pinned map](../migrate-uxplay-to-rust/design.md#source-map-and-order) to the [ledger](../migrate-uxplay-to-rust/reference.md#m0-provenance-ledger) and tracked Rust destinations. A destination is a responsibility, not evidence of copied code. |
| 1.2 | [Reference comparison](specs/reference-comparison/spec.md) | The [runner](../../../scripts/compare_m0.py) reads a frozen [manifest](../../../tests/fixtures/m0/lifecycle/manifest.json). It compares openplayd to the specification, not to an assumed UxPlay response. Keep the [build record](../migrate-uxplay-to-rust/reference.md#reference-build-record) separate. |
| 1.3 | [Startup diagnostics](specs/startup-diagnostics/spec.md) | Parse arguments once, select the OPTIONS handler, then announce only a successful bind. Closed event types prevent sender text from entering diagnostics. Check both port modes against the [lifecycle evidence](../migrate-uxplay-to-rust/testing.md#m0-lifecycle-evidence). |

## Risks / Trade-offs

- A fixed port can be occupied by unrelated software. Wait for the owned child to report its bind before probing. An ephemeral pass cannot replace no-argument startup.
- Process termination tests socket release, not graceful session draining. A socket snapshot plus source inspection is not a physical sender or LAN test.
- Keep one copy of measured results in the parent test plan. Update [local tasks](tasks.md) and only the corresponding parent M0 row when evidence changes.

## Migration Plan

Backfill the contracts without changing the binary. Run the per-task checks from the repository root, stage new paths, then run `python3 scripts/check_agents.py` and `openspec validate --all --strict --no-interactive`. Withdrawing this documentation change requires removing its map row and parent links together, not reverting the tested daemon.
