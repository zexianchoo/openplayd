## 9. M8 Native AirPlay pairing

[Issue #20](https://github.com/zexianchoo/openplayd/issues/20) · [Parent tasks 9.1–9.2](../migrate-uxplay-to-rust/tasks.md#9-m8-native-airplay-pairing) · [T8](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [ ] 9.1 Implement the [pairing provider](specs/pairing-provider/spec.md). Record provider review and approved wire limits, integrate opt-in session admission and pass bounded failure, isolation, timeout and shutdown regressions.
- [ ] 9.2 Verify [native sender pairing](specs/pairing-device/spec.md) on an authorized network after T2 and 9.1. Attach separate iPhone and Mac results and compare observable outcomes with the pinned reference.

## Evidence

Proposed only. No native provider selected, wire change approved or physical sender tested. Existing [synthetic T3 results](../implement-m3-sessions/evidence.md) are a regression baseline, not T8 acceptance. Record the first blocked step for each unsupported combination in [COMPATIBILITY.md](../../../COMPATIBILITY.md).
