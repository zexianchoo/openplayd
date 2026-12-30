## Why

[Issue #8](https://github.com/zexianchoo/openplayd/issues/8) separates measuring compatibility from deciding whether a candidate is ready. The existing local probe can test repeated connections and timing calculations, but passing those tests cannot establish receiver or device support.

## What Changes

- Specify the existing loopback preflight and synthetic timing checks separately from the integrated [T7 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix).
- Allow explicitly labeled 0.x development prereleases without granting feature support. Review source and optional binary distributions separately.
- Define how the [compatibility report](../../../COMPATIBILITY.md) records unsupported combinations and how the [release checklist](../../../MAINTAINING.md#m7-release-checklist-issue-8) uses evidence.
- Track completed work and remaining blockers in [tasks](tasks.md) without closing either [parent task](../migrate-uxplay-to-rust/tasks.md#8-m7-release).

## Capabilities

### New Capabilities

- `compatibility-matrix`: Task 8.1, soak measurements and per-feature sender evidence.
- `release-readiness`: Task 8.2, provenance, distribution notices, rollback and the promotion decision.

### Modified Capabilities

None. The current RTSP contract and migration gates are unchanged.

## Impact

This change documents M7 tests and review procedures. It does not enable playback, advertise on a LAN, run devices, publish artifacts or authorize a release. Integrated acceptance depends on issues #1 through #7.
