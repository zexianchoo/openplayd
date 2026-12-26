## 1. Receiver and playback
- [ ] 1.1 Document the supported direct handshake and clear source matrix. Write admission, ownership, size, redirect and cancellation tests first.
- [ ] 1.2 Wire opt-in direct play, sender-assisted playlists and ordinary video to real output. Gate advertisement on support and preserve existing modes.
- [ ] 1.3 Implement applied status, pause/resume, latest-seek-wins, timeline reset, bounded buffering and recovery, next clip, stop and reconnect. Prove stale events cannot publish.
- [ ] 1.4 Run feature checks, add operator instructions and record sanitized evidence, limitations and rollback.

## 2. Local continuity harness
- [ ] 2.1 Generate numbered moving video with audio markers in ordinary and HLS variants. Provide a loopback fault origin and real receiver/sink driver. No live Mac display, sound or LAN.
- [ ] 2.2 Cover the seek matrix and transition failure in `specs/playback-continuity/spec.md`, including latency, rebuffering, frozen output and audio-only advance. Prove positive and negative controls, cleanup and repeatability.
- [ ] 2.3 Exercise the opt-in YouTube player during playback where feasible. Record the exact route and any blocked steps separately from generated video and the earlier pre-publication relay.
- [ ] 2.4 Document reproducible commands, bounded offline CI coverage, versions, per-case thresholds and measured results. Do not report mock-only passes as end-to-end.

## 3. Integration and device gates
- [ ] 3.1 Run both fixture formats against the integrated receiver, repeat with injected network faults and compare with the healthy baseline. Confirm existing mirror and audio regression suites pass.
- [ ] 3.2 On an authorized idle Dell, verify direct iPhone YouTube and ordinary video separately per `../qualify-youtube-playback/specs/youtube-device/spec.md`. Verify mirroring separately, rollback and record remaining gaps. Do not cut over on local evidence alone.
