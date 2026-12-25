# Maintaining openplayd

Start small: one active migration slice, one regression case per bug, one place to check what works. This is a recommended routine for a solo maintainer, not a promised support schedule.

## What to borrow

| Example | Adopt here | Avoid for now |
|---|---|---|
| [librespot contribution guide](https://github.com/librespot-org/librespot/blob/dev/CONTRIBUTING.md) | Ask for a minimal reproduction and check local playback independently before blaming the receiver. | Closing a report just because the user cannot test a specific platform. |
| [Shairport Sync issue form](https://github.com/mikebrady/shairport-sync/blob/master/.github/ISSUE_TEMPLATE/Bug%20Report.yaml) | Collect receiver hardware, output path, software versions and sanitized diagnostics together. | Asking for entire configuration files or raw captures. |
| [FFmpeg FATE](https://github.com/FFmpeg/FFmpeg/blob/master/doc/fate.texi) | Keep small, repeatable input samples and compare against reviewed expected output on multiple platforms. | A dedicated build farm or large media archive. |
| [Tokio support policy](https://github.com/tokio-rs/tokio/blob/master/CONTRIBUTING.md) | State the toolchain and support scope explicitly. We test stable Rust on main. | LTS or backport promises before a stable release. |

## Once a week

1. Check failed CI first. Reproduce on the failing OS or request help. Record the first failing commit when known. A passing rerun alone does not explain a flaky test.
2. Triage new reports into confirmed regression, needs reproduction, unsupported capability or proposal. Link duplicates to a canonical issue. Ask for one missing observation at a time.
3. Pick one [migration task](openspec/changes/migrate-uxplay-to-rust/tasks.md). Record the input, expected result and acceptance gate in the issue. Keep tasks in OpenSpec and link the PR rather than copying a second roadmap into issues.
4. Review PRs for a failing-before test, scope, shutdown behavior, license provenance and documentation. Read diffs even for automated edits. If working alone, use a draft PR and a separate review pass. Request independent review for authentication or native bindings.

## Monthly or after an upstream release

Compare the pinned UxPlay tag with upstream release notes. Classify each relevant change as applicable, intentionally different or deferred. Add a reproduction before porting a fix. Never move the reference silently. Review dependencies, licenses and CI action updates in separate PRs. Recheck open interoperability reports against the latest supported sender versions when hardware is available.

## M7 release checklist (issue #8)

Before promoting a feature or tagging a receiver release, attach evidence for each item to the candidate PR. Keep #8 open while required evidence is missing. Loopback OPTIONS tests alone cannot certify playback.

- [ ] Confirm #1 through #7 are integrated. Link T0–T6 evidence for every claim under the [test plan](openspec/changes/migrate-uxplay-to-rust/testing.md). Require green stable Rust checks on Linux, macOS and Windows and strict OpenSpec validation.
- [ ] Run T7: 100 connect/stop cycles and 30 minutes of clear A/V with zero panics, deadlocks, leaked session slots or unexpected disconnects. Review timing, queue bounds, teardown, memory drift and interruption results against the test plan.
- [ ] Publish the [compatibility report](COMPATIBILITY.md) before promotion. Separate simulated, pinned-reference and physical results. For each advertised OS/backend, link sanitized per-feature evidence for iPhone and Mac senders separately. Document unsupported, blocked and untested cases without claiming support.
- [ ] Audit each adapted file against the [source map](openspec/changes/migrate-uxplay-to-rust/design.md) and provenance ledger: source URL, revision, path, copyright, license, retained notices and dated changes. Review dependency, binding and plugin licenses separately.
- [ ] Inspect the distribution for credits, GPL-3.0-only license, required notices, matching corresponding source and build instructions. Verify version and commit, then follow the README from a fresh checkout. Exclude private fixtures, secrets and anything that plays protected (DRM) video. If FairPlay code ships, include its provenance notice.
- [ ] Rehearse rollback in a disposable local checkout of the candidate. Disable the milestone's advertised capability, revert its integration commit and rerun the previous fixture set. Start with defaults and verify loopback-only binding, no advertisement and a successful OPTIONS probe. Record both revisions, commands, OS and outcomes.
- [ ] List changes, limitations and tested rollback steps in release notes. Mark only evidenced tasks complete. Archive completed OpenSpec changes, update links and rerun validation.

**Block release** on failed checks, missing evidence for advertised combinations, unresolved distribution obligations or an unverified rollback. Remove unsupported claims and disable the corresponding capabilities before reassessment.

If a release regresses, document the affected versions and previous working tag. Revert the smallest change, retain the regression test and issue a new version rather than moving a published tag.
