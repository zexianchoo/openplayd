## ADDED Requirements

### Requirement: Verify the native daemon
The Rust workflow SHALL run `cargo build --locked --bin openplayd` on stable Rust on Linux, macOS and Windows, verify the native output and retain `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` on every platform.

#### Scenario: Native build succeeds
- **WHEN** the locked build succeeds
- **THEN** the job checks `target/debug/openplayd.exe` on Windows or `target/debug/openplayd` elsewhere before lint and tests.

#### Scenario: Missing output
- **WHEN** the expected file is absent or compilation fails
- **THEN** that job fails without cancelling sibling jobs.

Verification: run the build above and `test -f target/debug/openplayd` on Unix. In an empty scratch directory run the workflow check with each suffix before and after creating its expected file. Expect failure then success. Inspect all three PR jobs for native results.
