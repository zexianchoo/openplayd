## Decisions

Use stable Rust via RUSTUP_TOOLCHAIN and build before tests so a test harness cannot stand in for the daemon. Use Bash on each host to check a regular file with the native suffix. Keep matrix fail-fast disabled for independent platform results. Bound each job to ten minutes.

Keep one workflow. Linux handles formatting and the tracked-path map. Filter on PR base and push branch, group by workflow and full ref so unrelated PRs cannot cancel each other. Do not persist checkout credentials. The only upload is the [Debian 13 trial build](../implement-m9-mirroring/specs/debian-trial/spec.md) from the Linux job. PRs targeting `m9/**` also run, so changes stacked on an open PR are checked.

## Risks and rollback

A Linux setup failure can prevent shared checks. A cold runner may time out. Inspect step logs before changing the limit. If required checks reference the old map job, maintainers must reconcile them before merge. Revert the workflow change to restore the separate job.
