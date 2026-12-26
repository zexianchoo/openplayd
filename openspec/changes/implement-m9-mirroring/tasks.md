[M9 #21](https://github.com/zexianchoo/openplayd/issues/21) · [Prerequisite M8 #20](https://github.com/zexianchoo/openplayd/issues/20) · [Parent tasks 10.1 and 10.2](../migrate-uxplay-to-rust/tasks.md) · [Parent design](../migrate-uxplay-to-rust/design.md) · [T9 test plan](../migrate-uxplay-to-rust/testing.md)

## 10. M9 Native iPhone and Mac screen mirroring

- [ ] 10.1 Implement [mirror-session](specs/mirror-session/spec.md): opt-in native negotiation after M8 authorization, selected physical outputs, bounded shared-clock A/V, format recovery, failure and interruption cleanup. Verify the offline success and rejection cases before physical trials.
- [ ] 10.2 Qualify [mirror-device](specs/mirror-device/spec.md): run T9 independently on a physical iPhone and Mac for each claimed receiver and backend. Record physical synchronization, format changes, interruption, stop and reconnect. Separate YouTube routes and attach sanitized evidence to #21 for [#8](https://github.com/zexianchoo/openplayd/issues/8).

Progress on 10.1 as of December 25, 2026. The checked parts are in `main` behind the `mirroring` build feature, and the opt-in `--mirror` mode uses them. They were merged in [#30](https://github.com/zexianchoo/openplayd/pull/30) (setup replies and video decryption), [#32](https://github.com/zexianchoo/openplayd/pull/32) (video session), [#33](https://github.com/zexianchoo/openplayd/pull/33) and [#35](https://github.com/zexianchoo/openplayd/pull/35) (sound), and [#34](https://github.com/zexianchoo/openplayd/pull/34) and [#36](https://github.com/zexianchoo/openplayd/pull/36) (`--mirror` and its player):

- [x] Fixed `/fp-setup` replies (`src/auth/fairplay/`), refusing a wrong length, version or mode.
- [x] Pairing-derived video key and frame decryption (`src/media/sealed.rs`), stopping on the first frame that fails. Tested against packets from an independent sender.
- [x] Video-only session negotiation and cleanup (`src/mirror/`) and one bounded `ffplay` window (`src/output/player.rs`). Tested with a simulated sender and [one Mac run](#--mirror-with-a-real-mac-december-25-2026).
- [x] Opt-in sound with `--sound` (`src/mirror/sound.rs`, `src/media/eld.rs`): one AAC-ELD stream, alone or beside video, with refusals and teardown. Tested with a simulated sender and in-memory outputs only. No audio device was opened, and nothing was heard.
- [ ] Audio advertisement ([bits to try](design.md#mirrored-sound)), the shared clock, format recovery and a selected audio device.

Check with `cargo test --locked --features discovery,mirroring`.

## Evidence

### Merged code, simulated only

[PR #30](https://github.com/zexianchoo/openplayd/pull/30) reports 156 passing tests with `discovery,mirroring` on macOS. The frame tests use synthetic secrets and an independent sender, not device captures.

### `--mirror` with a real Mac, December 25, 2026

The release build ran on the same Mac as the sender.

| Commit | Result |
| --- | --- |
| `3983bba` | Pairing, `/fp-setup`, session `SETUP` and `RECORD` succeeded. The Mac then stopped without a stream `SETUP`. Its log said `Display description count: 0`, because `/info` had no `displays` entry. |
| `4a407c2` | With one 1920x1080 display in `/info`, the Mac started a screen stream. The `ffplay` window showed the desktop and a moving test pattern for 33 seconds. SIGINT ended the session and closed the window. |

Delay and frame rate were not measured. Sound, rotation, reconnect, long runs and iPhone mirroring were not tested.

### Temporary probe with a real Mac, December 25, 2026

The probe is test code on the `m9/probe` branch, not in `main`. The sender was a Mac that reported `AirPlay/1015.8.1`. The receiver ran on the same Mac. Full notes are on [#21](https://github.com/zexianchoo/openplayd/issues/21).

| Run | Probe commit | Result |
| --- | --- | --- |
| 5 | `e873910` | The Mac paired, then stopped with an "unsupported" error before any `SETUP`. |
| 6 and 7 | not recorded | The Mac wanted a sender authentication method. It accepted bit 14 (FairPlay), 23, 26 or 51. The last three stopped at token or MFi checks that the probe could not answer. |
| Unnumbered | `b0338a9` | With bits 7, 14, 30, 40, 46 and 48, the Mac used `/fp-setup` and started a type 110 screen stream. It sent no `ekey`. In 15 seconds, 417 frames arrived and all of them authenticated. |
| 13 | `a7f4d56` | No picture was seen. A later offline check found that ffplay drew no frames when they had no timestamps. |
| 14 | `e7aa503` | **Picture shown.** 878 frames decrypted, with 1 IDR frame and 1 codec record. A 960x540 ffplay window showed the Mac's desktop, legible and in the right colours. |

What these runs do not show:

- **Motion or delay.** The screen was static in run 14. In a separate offline test, ffplay fell about 0.9 s behind after 300 frames, and the cause is not known.
- **Sound, rotation, reconnect or long runs.** None were tested.
- **iPhone mirroring.** An iPhone connected to earlier probe versions but [never paired](../implement-m8-pairing/tasks.md#task-92). Whether it sends `ekey` is unknown.
- **`--mirror`.** The probe used its own copy of the decryption code. The run above tests `--mirror`.

This is not a T9 pass. Tasks 10.1 and 10.2 stay open. No supported sender, output, timing or teardown result is claimed. Keep #21 open pending acceptance.
