## 1. M0 Reference and configuration

[Issue #1](https://github.com/zexianchoo/openplayd/issues/1) · [M0 task specifications and evidence](../implement-m0-reference/tasks.md) · [T0](testing.md#acceptance-matrix)

- [x] 1.1 Pin the upstream release and map source responsibilities to Rust modules. [Source map and pin checks](../implement-m0-reference/specs/source-map/spec.md).
- [x] 1.2 Record reference build, CLI defaults and per-file license ledger. Add sanitized fixture manifest and comparison runner. [Reference comparison contract](../implement-m0-reference/specs/reference-comparison/spec.md).
  - [Defaults and ledger](reference.md), [fixture](../../../tests/fixtures/m0/lifecycle/manifest.json) and [runner](../../../scripts/compare_m0.py) available. [Unmodified build and CLI comparison](../implement-m0-reference/tasks.md#isolated-cli-comparison) completed separately from the probe replay.
- [x] 1.3 Extract configuration and diagnostics, then pass T0 including restart. [Startup contract](../implement-m0-reference/specs/startup-diagnostics/spec.md) and [local evidence](testing.md#m0-lifecycle-evidence).

- [x] 1.4 Add [help and version switches](../implement-m0-reference/specs/cli-information/spec.md) with original project identity and explicit capability boundaries.

## 2. M1 Transport
- [x] 2.1 Introduce checked byte readers, injectable chunk reader and bounded framing. Preserve the current bodyless contract. [Spec](../implement-m1-transport/specs/bounded-reader/spec.md) · [Evidence](../implement-m1-transport/evidence.md#21-bounded-reader)
- [x] 2.2 Split request, response and dispatch. Add T1 segmentation replay and review upstream differences. [Spec](../implement-m1-transport/specs/transport-dispatch/spec.md) · [Evidence](../implement-m1-transport/evidence.md#22-transport-dispatch)
- [x] 2.3 Propose explicit body size limits and allowed methods before accepting any payloads. [Spec](../implement-m1-transport/specs/body-policy/spec.md) · [Evidence](../implement-m1-transport/evidence.md#23-body-policy)

[T1 evidence, source review and proposed limits](m1-transport.md). Combined probe replay passes. Only the [opt-in local ingress](../integrate-receiver-runtime/tasks.md) accepts a bounded SDP body. Upstream network behavior remains unverified.

## 3. M2 Discovery
- [ ] 3.1 Complete the [discovery change](../add-receiver-discovery/tasks.md) and attach T2 second-host evidence. [Discovery acceptance](../implement-m2-discovery/specs/discovery-acceptance/spec.md): isolated listener and fake-registrar tests pass locally. [Two LAN cycles passed](../implement-m2-discovery/evidence.md#two-host-retry-december-29-2026-utc); interface changes and the full platform matrix remain open.

## 4. M3 Session lifecycle
[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) · [Task specs and progress](../implement-m3-sessions/tasks.md) · [T3 evidence and blockers](../implement-m3-sessions/evidence.md). The registry now drives local publication, authorized paired output and HLS control. These use scoped policies, not Apple pairing.

- [x] 4.1 Add [typed events, state transition table, session registry and shutdown coordinator](../implement-m3-sessions/specs/session-transitions/spec.md).
- [x] 4.2 Add [authorization provider boundary and denial fixtures](../implement-m3-sessions/specs/authorization-boundary/spec.md). Review provider provenance and pass T3 before enabling any real provider.

## 5. M4 Audio
- [x] 5.1 Implement virtual clock, timestamp conversion, reorder window and flush logic. [Spec](../implement-m4-audio/specs/audio-clock-reordering/spec.md) · [Evidence](../implement-m4-audio/tasks.md#51-clock-and-reordering)
- [x] 5.2 Deliver synthetic audio to a null sink and pass T4 loss and wrap cases. [Spec](../implement-m4-audio/specs/audio-null-output/spec.md) · [Evidence](../implement-m4-audio/tasks.md#52-null-output)

[M4 task contracts and evidence](../implement-m4-audio/tasks.md) cover the isolated library under [T4](testing.md#t4-headless-audio). [Integrated tests](../integrate-receiver-runtime/tasks.md) also exercise the audio queue with a local publisher and the paired owner with an expiring grant.

## 6. M5 Video and output
- [x] 6.1 Add format events, clear-frame reassembly, queue limits and reset handling. [Isolated RGBA contracts](../implement-m5-video/specs/video-reassembly/spec.md) and [results](../implement-m5-video/evidence.md).
- [ ] 6.2 Integrate optional renderer and collect T5 timing, stall and teardown evidence. [Headless checks](../implement-m5-video/specs/renderer-validation/spec.md) passed, [real-time headless timing passed](../../../COMPATIBILITY.md#timed-native-headless-output), physical output and reference trials remain open.

- [x] 6.3 Integrate [bounded native PCM](../implement-m5-video/specs/native-audio-output/spec.md) with paired video, authorization, pause, flush, backpressure and teardown. [Headless evidence](../implement-m5-video/evidence.md#63-native-pcm-output).

## 7. M6 HLS
- [x] 7.1 Implement [per-session playlist storage, language selection and request cancellation](../implement-m6-hls/specs/playlist-lifecycle/spec.md).
- [x] 7.2 Add [acknowledged seek, rate and stop operations](../implement-m6-hls/specs/playback-commands/spec.md). Pass T6 with local fixtures.

- [x] 7.3 Add local, operator-selected [clear MPEG-TS VOD output](../implement-m6-hls/specs/local-hls-output/spec.md). [Decode comparison](../implement-m6-hls/evidence.md#local-output-73).

The initial two [M6 tasks](../implement-m6-hls/tasks.md) passed with [isolated local fixtures](../implement-m6-hls/evidence.md) at `9771e1c`. The registry now owns per-session controllers. A live playlist and playback backend is not wired to the daemon.

## 8. M7 Release
- [ ] 8.1 Run T7 soak and per-platform sender matrix. Document unsupported combinations. [Spec](../implement-m7-release/specs/compatibility-matrix/spec.md) · [Preflight and blockers](../implement-m7-release/tasks.md#81-compatibility-matrix)
- [ ] 8.2 Review provenance and distribution notices, validate rollback, publish compatibility report before promoting features. [Spec](../implement-m7-release/specs/release-readiness/spec.md) · [Review and blockers](../implement-m7-release/tasks.md#82-release-readiness)

For M7, require T8 before claiming native pairing and T8 plus T9 before claiming native screen mirroring. Neither a loopback publisher nor a successful browser relay meets these gates.

## 9. M8 Native AirPlay pairing

[Issue #20](https://github.com/zexianchoo/openplayd/issues/20) · [M8 tasks](../implement-m8-pairing/tasks.md) · [T8](testing.md#acceptance-matrix)

- [x] 9.1 Integrate a [reviewed native pairing provider](../implement-m8-pairing/specs/pairing-provider/spec.md) with bounded admission, cancellation, expiry and per-session authorization. Keep the default probe unchanged.
- [ ] 9.2 Verify [first pair, rejection and reconnect](../implement-m8-pairing/specs/pairing-device/spec.md) on independent iPhone and Mac senders after T2. Record failures and reference differences. On December 25, 2026, one Mac paired with a temporary probe and with `--mirror`, not with `--native`. No iPhone has paired. This does not meet T8. [Evidence](../implement-m8-pairing/tasks.md#task-92).

## 10. M9 Native iPhone and Mac screen mirroring

[Issue #21](https://github.com/zexianchoo/openplayd/issues/21) · [M9 tasks](../implement-m9-mirroring/tasks.md) · [T9](testing.md#acceptance-matrix)

- [ ] 10.1 Integrate [native mirror negotiation and synchronized output](../implement-m9-mirroring/specs/mirror-session/spec.md) after M8. Reject unsupported routes, recover from format changes and release both outputs on failure. The opt-in `--mirror` mode is merged with video and optional sound. Format changes are handled but have only been tested with a simulated sender. `--sound DEVICE` selects the sound output, and has only been checked with silence. Sender-clock synchronization has passed simulated checks. Physical display and speaker timing remain unverified. [Progress](../implement-m9-mirroring/tasks.md).
- [ ] 10.2 Qualify [physical mirroring](../implement-m9-mirroring/specs/mirror-device/spec.md) on both sender families. Measure speaker and display timing, interruption, stop and reconnect. One Mac has mirrored to `--mirror` in short runs, and has sent sound to a test build, on December 25, 2026. No iPhone has mirrored. This does not meet T9. [Evidence](../implement-m9-mirroring/tasks.md#evidence). Track [direct YouTube AirPlay](../qualify-youtube-playback/tasks.md#2-direct-sender) separately.

## 11. M10 Receiver parity

[Proposal](../add-receiver-parity/proposal.md) · [Tasks and evidence](../add-receiver-parity/tasks.md) · [T10](testing.md#acceptance-matrix). These five library features have experimental implementations, not a supported release. See the [full baseline inventory and remaining work](parity.md).

- [ ] 11.1 [Remember trusted senders](../add-receiver-parity/specs/persistent-pairing/spec.md) across restarts with fresh authorization and revocation.
- [ ] 11.2 [Play standalone ALAC](../add-receiver-parity/specs/standalone-alac/spec.md) without video and verify lossless decode before gain. [Offline evidence](../add-receiver-parity/music.md), device checks pending.
- [ ] 11.3 [Display now-playing metadata and artwork](../add-receiver-parity/specs/now-playing-artwork/spec.md) only for the current track and owner.
- [ ] 11.4 [Apply native sender volume](../add-receiver-parity/specs/sender-volume/spec.md) with mute, limits and accurate readback independent of system volume. [Offline checkpoint](../add-receiver-parity/tasks.md#114-sender-volume-checkpoint).
- [ ] 11.5 [Configure video profiles](../add-receiver-parity/specs/video-profiles/spec.md) and verify actual negotiation, geometry, timing and decoder selection.

## 12. M11 Receiver configuration and access

[Proposal](../configure-receiver-access/proposal.md) · [Tasks and evidence](../configure-receiver-access/tasks.md) · [T11](testing.md#acceptance-matrix)

[Offline M11 checks](../configure-receiver-access/tasks.md#offline-evidence-2026-12-28) exercise the CLI and public policies. Reference, physical and native provider integration gates remain open.

- [ ] 12.1 [Receiver startup](../configure-receiver-access/specs/receiver-startup/spec.md): resolve files and arguments, check information exits and safe diagnostics.
- [ ] 12.2 [Receiver identity and ports](../configure-receiver-access/specs/receiver-identity-ports/spec.md): exercise name and ID selection, port expansion and concurrent receivers.
- [ ] 12.3 [Receiver discovery paths](../configure-receiver-access/specs/receiver-discovery-paths/spec.md): qualify both DNS-SD services, BLE handoff, loss and withdrawal using 12.2 endpoints.
- [ ] 12.4 [Receiver admission](../configure-receiver-access/specs/receiver-admission/spec.md): enforce device lists and credential modes, then verify return and revocation with M10 11.1.

## 13. M12 Media output

[Proposal](../configure-media-output/proposal.md) · [Tasks and evidence](../configure-media-output/tasks.md) · [T12](testing.md#acceptance-matrix)

- [ ] 13.1 [Output routing and synchronization](../configure-media-output/specs/output-routing-sync/spec.md): verify sink selection, suppression, latency and both clocks. [Offline checkpoint](../configure-media-output/tasks.md#131-routing-and-sync-checkpoint).
- [ ] 13.2 [Session gain curve](../configure-media-output/specs/session-gain-curve/spec.md): extend 11.4 and measure initial, flat and tapered levels. [Offline checkpoint](../configure-media-output/tasks.md#132-gain-curve-checkpoint).
- [ ] 13.3 [Renderer selection](../configure-media-output/specs/renderer-selection/spec.md): qualify decode, conversion, color and both sink branches.
- [ ] 13.4 [Display and frame reporting](../configure-media-output/specs/display-frame-reporting/spec.md): extend 11.5 and verify window behavior, rates and reports.

## 14. M13 Playback policies

[Proposal](../complete-playback-policies/proposal.md) · [Tasks and evidence](../complete-playback-policies/tasks.md) · [T13](testing.md#acceptance-matrix)

- [ ] 14.1 [HLS player and language](../complete-playback-policies/specs/direct-hls-selection/spec.md): wire ordered preferences and original audio into direct output. Verify actual audio across seeks and clip changes.
- [ ] 14.2 [Ownership](../complete-playback-policies/specs/sender-ownership/spec.md): test competing senders before enabling opt-in handover across routes.
- [ ] 14.3 [Feedback recovery](../complete-playback-policies/specs/feedback-recovery/spec.md): inject missed feedback, stale timers and interrupted input. Measure reconnect and release.
- [ ] 14.4 [Desktop lifecycle](../complete-playback-policies/specs/desktop-lifecycle/spec.md): implement close, retention and inhibition policies and prove cleanup under faults.

## 15. M14 Receiver media export

[Proposal](../export-receiver-media/proposal.md) · [Tasks and evidence](../export-receiver-media/tasks.md) · [T14](testing.md#acceptance-matrix)

- [ ] 15.1 [MP4 recording](../export-receiver-media/specs/receiver-mp4-recording/spec.md): qualify muxing, rollover, finalization and HLS exclusion.
- [ ] 15.2 [Stream dumps](../export-receiver-media/specs/receiver-stream-dumps/spec.md): compare packet bytes, rotation and limits.
- [ ] 15.3 [RTP forwarding](../export-receiver-media/specs/receiver-rtp-forwarding/spec.md): verify selected destinations, payloads and cancellation.
- [ ] 15.4 [Private sidecars](../export-receiver-media/specs/receiver-private-sidecars/spec.md): extend M10 and verify replacement, permissions and expiry.

## 16. M15 Public library and end-to-end qualification

[Proposal](../qualify-receiver-e2e/proposal.md) · [Tasks and evidence](../qualify-receiver-e2e/tasks.md) · [T15](testing.md#acceptance-matrix)

- [ ] 16.1 [Public receiver lifecycle](../qualify-receiver-e2e/specs/public-receiver-lifecycle/spec.md): expose reusable entry points and build a separate consumer from only public exports. Compare with the shipped CLI and verify teardown under failure.
- [ ] 16.2 [Offline receiver path](../qualify-receiver-e2e/specs/receiver-path-e2e/spec.md): extend the generated-media driver through the actual binary and selected renderers. Exercise both entry points, planted faults, reconnects, disabled capabilities and output inspection.
- [ ] 16.3 [Upstream comparison](../qualify-receiver-e2e/specs/upstream-differential/spec.md): map every stable behavior to tests. Capture paired reference and candidate results, including intentional differences.
- [ ] 16.4 [Physical journeys](../qualify-receiver-e2e/specs/physical-airplay-journeys/spec.md): run the Apple sender matrix, measure actual output, test recovery and verify rollback for each claimed combination.
- [ ] 16.5 [Release evidence](../qualify-receiver-e2e/specs/release-evidence-matrix/spec.md): automate bounded test tiers and artifact checks, perform integrated lifecycle and timing soaks, and publish the reviewed per-platform evidence matrix.

## 17. M16 Opt-in encrypted HLS playback

[Change](../play-encrypted-hls/tasks.md) · [T16](testing.md#acceptance-matrix)

- [x] 17.1 [Select supported encryption](../play-encrypted-hls/specs/hls-identity-playlists/spec.md)
- [x] 17.2 [Play bounded whole segments](../play-encrypted-hls/specs/hls-segment-playback/spec.md)

## 18. M17 Session-bound HLS access

[Change](../scope-hls-key-access/tasks.md) · [T17](testing.md#acceptance-matrix)

- [x] 18.1 [Restrict key requests](../scope-hls-key-access/specs/hls-key-transport/spec.md)
- [x] 18.2 [Isolate playback generations](../scope-hls-key-access/specs/hls-key-lifetime/spec.md)

## 19. M18 Opt-in AirPlay PIN

[Change](../make-airplay-pin-opt-in/tasks.md) · [T18](testing.md#acceptance-matrix)

- [ ] 19.1 [Select the PIN policy explicitly](../make-airplay-pin-opt-in/specs/airplay-pin-policy/spec.md)
- [ ] 19.2 [Isolate guest playback from trusted pairing](../make-airplay-pin-opt-in/specs/airplay-guest-session/spec.md)

## 20. M19 Receiver metrics and Prometheus

[Change](../expose-receiver-metrics/tasks.md) · [T19](testing.md#acceptance-matrix)

- [x] 20.1 [Collect bounded in-process measurements](../expose-receiver-metrics/specs/receiver-telemetry/spec.md)
- [x] 20.2 [Expose a bounded local scraper](../expose-receiver-metrics/specs/prometheus-loopback/spec.md)
- [x] 20.3 [Bind metrics to the receiver lifetime](../expose-receiver-metrics/specs/metrics-cli/spec.md)
- [x] 20.4 [Measure before and after tuning](../expose-receiver-metrics/specs/receiver-performance/spec.md)

## 21. M20 Receiver lifecycle performance

[Change](../tune-receiver-lifecycle/tasks.md) · [T20](testing.md#acceptance-matrix)

- [x] 21.1 [Finish a publication without an idle tick](../tune-receiver-lifecycle/specs/ingress-completion/spec.md)
- [x] 21.2 [Wake idle receiver admission on stop](../tune-receiver-lifecycle/specs/receiver-stop-wake/spec.md)
- [x] 21.3 [Wake the metrics endpoint on drop](../tune-receiver-lifecycle/specs/exporter-stop-wake/spec.md)
- [x] 21.4 [Rank measured issues and recheck each fix](../tune-receiver-lifecycle/specs/receiver-contention/spec.md)
