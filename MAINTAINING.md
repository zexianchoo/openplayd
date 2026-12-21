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

## Before tagging

- Require green Linux, macOS and Windows Rust checks and strict OpenSpec validation. Follow the [test matrix](openspec/changes/migrate-uxplay-to-rust/testing.md). Separate passing, blocked and untested combinations.
- Test the README from a fresh checkout. Confirm version, source commit, credits, license notices, corresponding source and build instructions. List user-visible changes, known limitations and rollback steps in release notes.
- Only mark tasks complete with linked evidence. Archive completed OpenSpec changes, update links to archived artifacts and rerun validation. Do not tag a playback release on the strength of OPTIONS tests.
- If a release regresses, document the affected versions and previous working tag. Revert the smallest change, retain the regression test and issue a new version rather than moving a published tag.
