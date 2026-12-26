## Context and boundaries

The owner reported a frozen picture after seeking on the Dell on 2026-12-26. The running **UxPlay** pilot logged a playlist error, HTTP 404 and pipeline errors at 17:50:14 UTC during a transition, then a fresh HLS playlist on playbin 2 at 17:50:15 and seeks at :24, :30, :34 and :38. Stop followed at :59. These events are a reproduction lead, not proof of the cause or an openplayd failure. Replay both an isolated seek and a seek after a failed transition.

## Decisions

- Reuse the established session owner and M6 acknowledgement model. Bind control, playlist delivery (including sender-assisted requests when negotiated), transport and decoder to one active generation. Do not advertise direct support from a probe, mirror-only mode or unavailable backend. Document the supported handshake and event ordering using authorized clear fixtures.
- Bound source resolution, redirects, fetches, bytes, queue duration and retries. Validate every target, including nested playlist URLs, redirects and resolved addresses. Deny local services, metadata addresses and unapproved private destinations. Local fixture origins require an explicit test-only allowlist. Keep tokens, signed URLs, identifiers and content out of logs.
- Flush obsolete samples on a seek, restart decode from a usable keyframe, suppress preroll before target, and rebase both presentation clocks. Coalesce rapid scrubs. Distinguish requested rate from buffering and actual output progress. The last explicit pause or play wins, including while stalled. Fence callbacks from replaced sessions and failed starts.
- Keep transport, decode and sink progress independently observable. Use monotonic deadlines and bounded recovery. Record first post-seek presentation, maximum frame gap, audio gap, A/V offset, rebuffer duration and sanitized outcome. A successful request or advancing position alone is not playback evidence.

## Verification and rollout

Use an isolated sender and origin on loopback with generated moving pictures carrying frame numbers and timestamped audio markers. Drive the real receiver through its public control path and real decoder into offscreen video and silent audio sinks. Validate the detector with injected frozen output, audio-only advance and intentional pauses. No Mac window, capture, focus change, audible sound, LAN advertisement or external network in automated checks. Keep the real YouTube run separately opt-in, anonymous and headless where feasible. A blocked route is not a pass. Preserve existing physical YouTube criteria and report actual iPhone output separately for each route. Stage side by side, never interrupt active playback or advertise duplicate receivers, and retain the working receiver for rollback.
