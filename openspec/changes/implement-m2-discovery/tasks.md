## 1. Task 3.1 offline implementation

- [x] 1.1 Define [discovery-acceptance](specs/discovery-acceptance/spec.md) for [issue #3](https://github.com/zexianchoo/openplayd/issues/3) and map [parent task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery) to [T2](../migrate-uxplay-to-rust/testing.md#acceptance-matrix).
- [x] 1.2 Implement explicit selection and the listener guard with fake registrar tests for bind, registration, interface changes, OPTIONS and shutdown.
- [x] 1.3 Build a scoped DNS-SD adapter and test records and acknowledgements offline.
- [x] 1.4 Document [backend review](design.md#backend-and-provenance-review), [trusted-network boundaries](design.md#migration-plan), [checklist mapping](../add-receiver-discovery/tasks.md) and [evidence](evidence.md).
- [x] 1.5 Add feature checks to CI, update AGENTS.md, and run default, discovery, map and strict OpenSpec validation locally.

## 2. Integration and acceptance

- [x] 2.1 After [#2](https://github.com/zexianchoo/openplayd/issues/2), integrate explicit options, admission, idle interface checks and graceful stop in the daemon. Verify exit status, default startup and restart.
- [ ] 2.2 Collect Linux, macOS and Windows matrix results and verify scoped behavior on each target.
- [ ] 2.3 Attach authorized second-host T2 evidence including failure cases and cache timing before completing parent task 3.1.

See [evidence and blockers](evidence.md). The [December 28 two-host attempt](evidence.md#trusted-lan-attempt-december-28-2026) stopped before publication. No reference comparison.
