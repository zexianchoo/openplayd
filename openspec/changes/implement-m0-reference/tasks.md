## 1. M0 reference and configuration

[Issue #1](https://github.com/zexianchoo/openplayd/issues/1) · [Parent tasks](../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration) · [T0](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 1.1 [Source map](specs/source-map/spec.md): verify the pinned release and tracked destinations.
  - 2026-12-21: tag lookup returned `df67c212a433cf6dda3676dd40c097900d24e645`. The M0/T0 row and ledger agree on four source files including the companion header. `git ls-files --error-unmatch` found all three Rust destinations. No blocker.
- [ ] 1.2 [Reference comparison](specs/reference-comparison/spec.md): verify reference build, defaults, per-file licenses, fixture and comparison runner.
  - 2026-12-21: [defaults and ledger](../migrate-uxplay-to-rust/reference.md) recorded. `cargo build --locked` and `python3 scripts/compare_m0.py` passed. The [synthetic case](../migrate-uxplay-to-rust/testing.md#m0-lifecycle-evidence) matched without fixture changes. Altered status, CSeq and Public expectations were rejected in memory.
  - Blocked: CMake absent from PATH and `pkg-config --exists gstreamer-1.0` unsuccessful. An isolated external build with measured flags and versions is still required. See [build prerequisites](../migrate-uxplay-to-rust/reference.md#reference-build-record). No UxPlay or device result claimed.
- [x] 1.3 [Startup diagnostics](specs/startup-diagnostics/spec.md): verify configuration and T0 including same-port restart.
  - 2026-12-21: macOS 27.3 arm64, Rust 1.100.1. Three configuration tests and both replay modes passed. The competing instance exited 1. The owned process terminated and a replacement answered on the same port without extra logs. [Full T0 observations and fixture checksum](../migrate-uxplay-to-rust/testing.md#m0-lifecycle-evidence). No local blocker.

## Change validation

The 1.2 negative replay exited 1 at `start OPTIONS response` as expected, with no raw child output. Initial strict validation flagged standalone verification sections that would be lost on archive. The procedures now live inside each requirement.

2026-12-21: after staging, `python3 scripts/check_agents.py` covered 14 components and `openspec validate --all --strict --no-interactive` passed all four items. `openspec status --change implement-m0-reference` found all four planning artifacts. Local links and anchors passed. Artifact completion does not clear the 1.2 build blocker.
