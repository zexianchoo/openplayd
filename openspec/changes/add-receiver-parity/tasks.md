## 11. M10 receiver parity

[Parent checklist](../migrate-uxplay-to-rust/tasks.md#11-m10-receiver-parity) · [T10](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [scope and issues](proposal.md#impact)

- [ ] 11.1 [Persistent pairing](specs/persistent-pairing/spec.md): qualify provider storage, implement opt-in enrollment, restart verification, list, forget and recovery. Test stale attempts and corrupt storage before device reconnects.
- [ ] 11.2 [Standalone ALAC](specs/standalone-alac/spec.md): negotiate music without video, compare decoded PCM exactly and test loss, interruption and sink cleanup. Confirm an audio-only selection from each sender.
- [ ] 11.3 [Now playing and artwork](specs/now-playing-artwork/spec.md): present bounded metadata and artwork, test stale covers, malformed images and teardown, then check real track changes.
- [ ] 11.4 [Sender volume](specs/sender-volume/spec.md): replace constant reads and acknowledged no-ops with applied gain, mute and readback. Measure all supported sound routes and verify the TV mixer stays unchanged.
- [ ] 11.5 [Video profiles](specs/video-profiles/spec.md): implement profile selection, transforms, decoder checks and delay adjustment. Qualify each supported combination against actual output, including seek and stall recovery.

- [ ] 11.6 [Integrate the optional AOC Media remote](specs/receiver-remote/spec.md): implement status first, verify shared fixtures with the companion agent, then qualify each control separately. Test app closure, stalled clients, lost connectivity and stale commands without interrupting playback.

## Order and evidence

**Standalone parity is 11.1–11.5.** Qualify those five against UxPlay with the remote disabled. Any controller-facing assertions in those tasks apply only when testing the optional 11.6 integration. Neither the app nor its socket is a prerequisite for receiver parity.

11.1, 11.2 and 11.5 can start independently on M8/M9. Use ephemeral pairing for 11.2 until 11.1 is ready. Start 11.4 on the existing mirror and direct paths. Finish its music coverage and integrate 11.3 after 11.2. No task requires an iOS change.

For each task, first add a failing case, then record the revision, exact commands, expected and observed values, platform, route, backend and blockers here. Follow the [comparison protocol](../migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned). Keep offline, reference and device results separate. Do not check off a row on simulated evidence alone.

**Proposal status:** no M10 implementation, reference comparison or device result yet. Existing mirroring and direct-video results are not M10 evidence.
