## 1. M0 reference and configuration

[Issue #1](https://github.com/zexianchoo/openplayd/issues/1) · [Parent tasks](../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration) · [T0](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 1.1 [Source map](specs/source-map/spec.md): verify the pinned release and tracked destinations.
  - 2026-12-21: tag lookup returned `df67c212a433cf6dda3676dd40c097900d24e645`. The M0/T0 row and ledger agree on four source files including the companion header. `git ls-files --error-unmatch` found all three Rust destinations. No blocker.
- [x] 1.2 [Reference comparison](specs/reference-comparison/spec.md): verify reference build, defaults, per-file licenses, fixture and comparison runner.
  - 2026-12-21: [defaults and ledger](../migrate-uxplay-to-rust/reference.md) recorded. `cargo build --locked` and `python3 scripts/compare_m0.py` passed. The [synthetic case](../migrate-uxplay-to-rust/testing.md#m0-lifecycle-evidence) matched without fixture changes. Altered status, CSeq and Public expectations were rejected in memory.
  - Follow-up: [unmodified scratch build](../migrate-uxplay-to-rust/reference.md#reference-build-record) succeeded with scratch CMake and a read-only GStreamer SDK. [Informational switches](#isolated-cli-comparison) measured separately from the daemon test.
- [x] 1.3 [Startup diagnostics](specs/startup-diagnostics/spec.md): verify configuration and T0 including same-port restart.
  - 2026-12-21: macOS 27.3 arm64, Rust 1.100.1. Three configuration tests and both replay modes passed. The competing instance exited 1. The owned process terminated and a replacement answered on the same port without extra logs. [Full T0 observations and fixture checksum](../migrate-uxplay-to-rust/testing.md#m0-lifecycle-evidence). No local blocker.

- [x] 1.4 Support standalone [informational switches](specs/cli-information/spec.md) without binding or echoing user input. The initial loopback prototype exited 1 for both switches. With the change, `cargo test --locked --test control informational` passed with and without discovery. The short and long versions return 0, no stderr and project-specific stdout. Mixed operations fail without echoing their arguments. The original comparison below describes the previous build, not the new CLI.

## Isolated CLI comparison

2026-12-21, issue #1, macOS 27.3 arm64. Compared the pinned UxPlay `df67c212a433cf6dda3676dd40c097900d24e645` with openplayd `f3f08ddc1edf6855c9c0154c1b4c5f3574e01dad`. For each binary pass **only** `-v` or `-h` in separate invocations. Use an empty scratch working directory and HOME, an environment limited to that HOME, `LC_ALL=C` and `PATH=/usr/bin:/bin`, closed stdin and a five-second timeout. Run via macOS `sandbox-exec` denying `network*`, mDNSResponder Mach lookup and file writes. Deny reads of the real home except the scratch area, read-only SDK and probe executable. Capture stdout and stderr separately.

| Input | UxPlay exit / output | openplayd exit / output |
|---|---|---|
| `-v` | 0, wrapper banner and version 1.73.7 on stdout (2 lines, 119 bytes), empty stderr | 1, empty stdout, fixed usage on stderr (42 bytes) |
| `-h` | 0, wrapper banner and 1.73.7 help on stdout (107 lines, 7019 bytes), empty stderr | 1, empty stdout, same usage on stderr (42 bytes) |

The first difference is exit status on `-v`. M0 accepts only `--port N`, so neither informational switch is an alias. This is an observed CLI difference, not an approved parity exception. No UxPlay server mode, advertisement, playback, credentials, physical sender or protected flow was tested.

## Integrated T0 replay

On the same integrated revision with stable Rust 1.100.1, `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0`, ran `cargo build --locked --bin openplayd`, then `python3 scripts/compare_m0.py` and `python3 scripts/compare_m0.py --default-port`. Both matched `m0/lifecycle` (SHA-256 `58c76c93a665fd048b4b7db87992a79698a193d23ded670a410568395f5f3cab`). Invalid input, occupied port, OPTIONS, termination, same-port restart and fixed diagnostics passed. This was a synthetic loopback check of openplayd only. No baseline was rewritten.

## Change validation

The 1.2 negative replay exited 1 at `start OPTIONS response` as expected, with no raw child output. Initial strict validation flagged standalone verification sections that would be lost on archive. The procedures now live inside each requirement.

2026-12-21: the original branch map covered 14 components and strict validation passed all four items. `openspec status --change implement-m0-reference` found all four planning artifacts. Local links and anchors passed. The later external build, not artifact completion, supplied the missing 1.2 evidence.

Integrated follow-up: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `python3 scripts/check_agents.py` (37 components) and `openspec validate --all --strict --no-interactive` (12 items) passed. The isolated reference build occupied 151 MiB in scratch.
