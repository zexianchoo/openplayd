## Why

An RTSP success response, a green build, a simulator or a moving browser video can all coexist with a frozen receiver. Proving parity requires a caller using the public Rust crate, the actual executable, a pinned upstream comparison, an independent Apple sender and observable output at the end of the path.

## What Changes

Define T15 as the release qualification plan for [all stable behaviors](../migrate-uxplay-to-rust/parity.md). Test the same revision through the public API and standalone executable. Keep fast regression tests separate from full offline playback, reference, native device and soak runs. Use one record per combination, not one project-wide badge.

## Capabilities

### New Capabilities
- `public-receiver-lifecycle`: 16.1, public crate boundary and binary parity.
- `receiver-path-e2e`: 16.2, generated inputs to independently inspected outputs.
- `upstream-differential`: 16.3, repeatable baseline comparison and option coverage.
- `physical-airplay-journeys`: 16.4, actual sender, display, speakers and rollback.
- `release-evidence-matrix`: 16.5, platform, soak, failure triage and release gates.

## Impact

Extends [release #8](https://github.com/zexianchoo/openplayd/issues/8), [pairing #20](https://github.com/zexianchoo/openplayd/issues/20) and [mirroring #21](https://github.com/zexianchoo/openplayd/issues/21). The [runbook](runbook.md) marks existing commands separately from planned drivers and physical work. No hardware action, public service access, release or compatibility claim is authorized by this proposal.
