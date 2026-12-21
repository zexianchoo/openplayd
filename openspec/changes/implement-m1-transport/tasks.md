## 2. M1 transport

[Issue #2](https://github.com/zexianchoo/openplayd/issues/2) · [Parent checklist](../migrate-uxplay-to-rust/tasks.md#2-m1-transport) · [T1 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 2.1 [Bounded reader](specs/bounded-reader/spec.md): checked byte reads, injectable chunks, header limits and EOF. [Five checks passed](evidence.md#21-bounded-reader).
- [x] 2.2 [Transport dispatch](specs/transport-dispatch/spec.md): verify response order and terminal errors and review upstream differences. [Replay and loopback passed, reference execution blocked](evidence.md#22-transport-dispatch).
- [x] 2.3 [Body policy](specs/body-policy/spec.md): distinguish current rejection from the proposed allowlist. [Five checks passed, no exception enabled](evidence.md#23-body-policy).

Checkmarks cover only the local contracts and [evidence](evidence.md). Combined integration and reference comparison depend on [M0](https://github.com/zexianchoo/openplayd/issues/1).
