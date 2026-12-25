[M9 #21](https://github.com/zexianchoo/openplayd/issues/21) · [Prerequisite M8 #20](https://github.com/zexianchoo/openplayd/issues/20) · [Parent tasks 10.1 and 10.2](../migrate-uxplay-to-rust/tasks.md) · [Parent design](../migrate-uxplay-to-rust/design.md) · [T9 test plan](../migrate-uxplay-to-rust/testing.md)

## 10. M9 Native iPhone and Mac screen mirroring

- [ ] 10.1 Implement [mirror-session](specs/mirror-session/spec.md): opt-in native negotiation after M8 authorization, selected physical outputs, bounded shared-clock A/V, format recovery, failure and interruption cleanup. Verify the offline success and rejection cases before physical trials.
- [ ] 10.2 Qualify [mirror-device](specs/mirror-device/spec.md): run T9 independently on a physical iPhone and Mac for each claimed receiver and backend. Record physical synchronization, format changes, interruption, stop and reconnect. Separate YouTube routes and attach sanitized evidence to #21 for [#8](https://github.com/zexianchoo/openplayd/issues/8).

Progress on 10.1, behind the `mirroring` build feature and not yet connected to any session or advertised:

- [x] Fixed `/fp-setup` replies (`src/auth/fairplay/`), refusing a wrong length, version or mode.
- [x] Pairing-derived video key and frame decryption (`src/media/sealed.rs`), stopping on the first frame that fails. Tested against packets from an independent sender.
- [ ] Session negotiation, outputs, shared clock, audio and cleanup.

Check with `cargo test --locked --features discovery,mirroring`. The receiver on `main` still cannot mirror.

Implementation depends on M8. No sender, backend, timing or teardown result is claimed. Keep #21 open pending acceptance.
