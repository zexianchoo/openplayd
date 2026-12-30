## Context

[Issue #8](https://github.com/zexianchoo/openplayd/issues/8) depends on #1–#7. The branch has a loopback OPTIONS probe, not the session registry or media sinks needed by [T7](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). The [parent tasks](../migrate-uxplay-to-rust/tasks.md#8-m7-release) remain open until integrated evidence exists.

## Goals / Non-Goals

Make the measurements reproducible and the promotion decision auditable. Do not change runtime capabilities, implement prerequisites, publish a release or treat a synthetic result as device evidence.

## Decisions

1. **Separate measurement from promotion.** [8.1](specs/compatibility-matrix/spec.md) defines what each observation can support. [8.2](specs/release-readiness/spec.md) requires a candidate-specific review of those observations, distribution and rollback. Updating the report alone never enables a feature.
2. **Test the existing boundary.** The [loopback harness](../../../tests/soak/main.rs) calls `serve` directly on one ephemeral listener. The second exchange detects premature disconnects. EOF and worker completion share a stop budget. This avoids a fixed port but bypasses binary admission and session ownership. Test-process RSS cannot substitute for daemon RSS.
3. **Keep synthetic time explicit.** The [scorer](../../../tests/soak/sync.rs) uses fixed marker slots rather than zipping received events, so loss cannot shift later pairs into a false match. Only observed sink times from a full integrated run qualify for T7. Device output and fault runs are separate measurements.
4. **Record gaps at the point of review.** Keep revision, environment, commands, measurements and limitations in the [report](../../../COMPATIBILITY.md). Link each checkpoint or blocker from [tasks](tasks.md). An absent capability differs from an untested available one. Never transfer a passing result between senders or output paths.

5. **Separate a preview from support.** A 0.x GitHub prerelease pins tested source for early adopters. Check the files actually distributed. Missing binary review excludes that binary; missing device or soak evidence excludes support claims, not the source preview. Stable promotion still uses the complete M7 checklist.

## Risks / Trade-offs

Short local runs cannot reveal all lifecycle leaks. Require the real registry, worker and socket counts after every stop. A source inventory can miss distributed plugins or notices. Check the candidate contents against the per-file ledger, not just the Cargo graph.

## Migration Plan

Backfill the probe and review evidence now. After integration, rerun applicable T0–T6 cases and T7, then apply the [release checklist](../../../MAINTAINING.md#m7-release-checklist-issue-8). If evidence is missing or superseded, withhold the claim. Rehearse the [parent rollback procedure](../migrate-uxplay-to-rust/design.md#migration-plan) before promotion. This specification itself changes no persistent state.
