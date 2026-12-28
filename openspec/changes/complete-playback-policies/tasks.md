## 14. M13 Playback policies

[Parent](../migrate-uxplay-to-rust/tasks.md) · [T13](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Reference options](../migrate-uxplay-to-rust/parity.md)

- [ ] 14.1 [HLS player and language](specs/direct-hls-selection/spec.md): wire ordered preferences and original audio into direct output. Verify actual audio across seeks and clip changes.
- [ ] 14.2 [Ownership](specs/sender-ownership/spec.md): test competing senders before enabling opt-in handover across routes.
- [ ] 14.3 [Feedback recovery](specs/feedback-recovery/spec.md): inject missed feedback, stale timers and interrupted input. Measure reconnect and release.
- [ ] 14.4 [Desktop lifecycle](specs/desktop-lifecycle/spec.md): implement close, retention and inhibition policies and prove cleanup under faults.

Begin 14.1 and the desktop mock independently. Use 14.2 generations in 14.3 and 14.4 before integrating. Record library and CLI results, pinned reference differences and physical observations separately under [T15](../qualify-receiver-e2e/runbook.md). No implementation or qualification yet.
