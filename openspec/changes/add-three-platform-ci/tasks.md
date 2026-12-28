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

### 2026-12-28: Debian setup within the ten-minute limit

Linux took 9m02s on run 52240253311. In main run 52240101012 the compiler container took 90s, followed by 49s just to build the separate test image. Prepare that image during compilation, after all time-sensitive tests. Only the preparation overlaps. The isolated test and the artifact upload remain sequential.

Local check: extract the Linux build and check steps from the workflow and execute them under Bash with a `docker` stub on `PATH`. Have each build wait for the other to start, then fail the image build, the compiler or both. All three combinations stopped before packaging. The successful pair ran one check with `--network none`, a failed check returned nonzero, and the standalone one-argument script still built its own image and ran the check. These are shell control-flow tests, not Docker or playback evidence.

### 2026-12-28: slow Ubuntu package mirror

Run 52241741370 passed on all platforms, with Linux finishing in 7m01s. The combined main run 52243148436 then exhausted its budget before starting the URL tests: package setup spent over seven minutes fetching lists and a fraction of FFmpeg's dependencies from the runner mirror. Separate setup from playback, cap each index fetch at 20s and each package fetch at 35s. Retry acquisition once with the Ubuntu archive, then install without downloads. The job still has ten minutes.

Local Bash check of the parsed install step with `sudo` stubbed and `VERSION_CODENAME=resolute`: a healthy mirror used one fetch, a failed index or timed-out package fetch switched to the signed base, updates and security suites, and each successful case installed once. Two fetch failures prevented installation. An installation error was fatal without a retry. This simulated the branches, not the Ubuntu servers.
