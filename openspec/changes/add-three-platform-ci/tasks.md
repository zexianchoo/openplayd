## 1. Rust workflow

- [x] 1.1 Implement and locally exercise [native builds](specs/native-builds/spec.md).
- [x] 1.2 Verify [CI budget](specs/ci-budget/spec.md) against the parsed workflow.

The native-build contract now includes the short 100-session PCM process test within each existing job. It requires only the Python standard library and the built executable. It does not enable discovery, use a codec or trigger the manual 30-minute test.

## Evidence

Baseline `3ab0156`: Ruby YAML assertions for a single job definition and explicit daemon build failed (three matrix entries plus a separate map job, no daemon build).

2026-12-21, local verification:

- macOS arm64, stable Rust 1.100.1: `cargo build --locked --bin openplayd` produced a Mach-O arm64 executable. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked -q` passed (1 unit and 6 loopback tests).
- Ruby YAML inspection per the budget spec passed: one three-OS matrix, Linux-only shared checks, read-only contents, main filters, ten-minute limit, distinct concurrency keys for two PRs and main, same key on repeated PR ref.
- Ran the parsed Bash check with `RUNNER_OS` set to Linux, macOS and Windows in separate scratch directories. All three rejected missing and wrong-suffix files and accepted the expected file. These are simulated filesystem checks, not hosted results.
- `python3 scripts/check_agents.py` covered 10 components. `openspec validate --all --strict --no-interactive` passed all four items.

Hosted verification: see the [branch PR](https://github.com/zexianchoo/openplayd/pulls?q=head%3Aci%2Fthree-platform-build) for results after push. Live cancellation and main push behavior are not exercised deliberately. No reference or device tests.
