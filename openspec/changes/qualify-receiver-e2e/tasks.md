## 16. M15 Public library and end-to-end qualification

[Migration checklist](../migrate-uxplay-to-rust/tasks.md) · [T15](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Runbook](runbook.md) · [Issues](proposal.md#impact)

- [ ] 16.1 [Public receiver lifecycle](specs/public-receiver-lifecycle/spec.md): expose reusable entry points and build a separate consumer from only public exports. Compare with the shipped CLI and verify teardown under failure.
- [ ] 16.2 [Offline receiver path](specs/receiver-path-e2e/spec.md): extend the generated-media driver through the actual binary and selected renderers. Exercise both entry points, planted faults, reconnects, disabled capabilities and output inspection.
- [ ] 16.3 [Upstream comparison](specs/upstream-differential/spec.md): map every stable behavior to tests. Capture paired reference and candidate results, including intentional differences.
- [ ] 16.4 [Physical journeys](specs/physical-airplay-journeys/spec.md): run the Apple sender matrix, measure actual output, test recovery and verify rollback for each claimed combination.
- [ ] 16.5 [Release evidence](specs/release-evidence-matrix/spec.md): automate bounded test tiers and artifact checks, perform integrated lifecycle and timing soaks, and publish the reviewed per-platform evidence matrix.

16.1 and the reference inventory can start independently. Run the applicable 16.2 cases as each feature lands, then compare identical builds in 16.3 and 16.4. Do not wait for all features to qualify a single route. Full parity requires every supported reference behavior. The runbook is a plan, not a completed test report.
