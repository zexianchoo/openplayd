## Reference and boundaries

Compare the [v1.73.7 options](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/README.md) with the [pinned build](../migrate-uxplay-to-rust/reference.md). Test behavior, not just argument parsing. Use [M6 selection](../implement-m6-hls/specs/playlist-lifecycle/spec.md) as a regression check, not evidence for [direct HLS](../implement-direct-airplay-playback/specs/direct-airplay/spec.md).

## Decisions

- **HLS:** pass a typed player preference and ordered language list to the direct path. The CLI alone reads the environment. Resolve an eligible audio group per variant before fetching segments. Bound candidates and reapply the same policy on replacement. Keep requests behind the existing relay and target policy even with optional GStreamer playback. A selected backend may not receive an unrestricted origin URL.
- **Ownership:** serialize changes to one output owner across music, mirror and direct routes. Bind callbacks, timers and pending loads to a generation. Verify the incoming grant and requested format before retiring the prior owner. Fail closed if cleanup fails. This deliberately does not allow any connecting socket to eject a sender.
- **Time:** use monotonic feedback deadlines, not accumulated sleeps, decoded pictures or incoming media bytes. An interrupted control link, a paused player and a stalled source are different inputs. Keep mandatory cleanup and grant expiry even with the feedback timeout disabled. Measure reference timer granularity rather than promising sub-second equivalence.
- **Desktop:** keep a reusable surface separate from a session. Retention never retains authorization, audio buffers or readiness. Treat desktop inhibition as a scoped backend resource. Use a fake surface and inhibitor for unattended tests. Avoid process-wide changes.

## Rollout and rollback

Gate each policy by supported route and backend. Keep current behavior when not selected. Compare both settings against the reference, including documented platform defaults. Disable an unsupported option without advertising it. Release timers, retained surfaces and inhibition on shutdown, including partial startup failure. No migration of saved configuration is required.
