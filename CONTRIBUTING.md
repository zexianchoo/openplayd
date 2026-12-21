# Contributing to openplayd

Start with the [README](README.md) to see what actually works. A small reproduction or a clearer test is as useful as a new feature. Search existing issues first. For a new behavior, discuss the relevant [migration scope](openspec/changes/migrate-uxplay-to-rust/design.md) before implementing it.

1. Branch from `main`. Keep one user-visible change per PR. Add a regression test that fails before the fix where possible.
2. Use stable Rust with rustfmt and Clippy. Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`.
3. For behavior changes update the affected OpenSpec scenarios and run `openspec validate --all --strict --no-interactive`. A typo fix does not need a proposal.
4. Include steps, OS, results and untested hardware in the PR. Separate a simulated result from a physical device test. Use synthetic data and redact identifiers, tokens and local paths.
5. Contribute only material you may distribute under the project license. Identify adapted sources by URL, revision and file. Keep required notices and date modifications. Do not submit private media, secrets or unreviewed third-party code.
