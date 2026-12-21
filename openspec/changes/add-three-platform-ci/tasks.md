## 1. Rust workflow

- [ ] 1.1 Implement and locally exercise [native builds](specs/native-builds/spec.md).
- [ ] 1.2 Verify [CI budget](specs/ci-budget/spec.md) against the parsed workflow.

## Evidence

Baseline: `.github/workflows/test.yml` has three matrix entries plus a map job, unfiltered events, repeated formatting and no explicit daemon build. Hosted results pending. Record the native run in the PR to avoid a second documentation-only run.
