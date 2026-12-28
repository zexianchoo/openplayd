## Context and boundaries

The owner reported a frozen picture after seeking on the Dell on 2026-12-26. The running **UxPlay** pilot logged a playlist error, HTTP 404 and pipeline errors at 17:50:14 UTC during a transition, then a fresh HLS playlist on playbin 2 at 17:50:15 and seeks at :24, :30, :34 and :38. Stop followed at :59. These events are a reproduction lead, not proof of the cause or an openplayd failure. Replay both an isolated seek and a seek after a failed transition.

## Decisions

- Reuse the established session owner and M6 acknowledgement model. Bind control, playlist delivery (including sender-assisted requests when negotiated), transport and decoder to one active generation. Do not advertise direct support from a probe, mirror-only mode or unavailable backend. Document the supported handshake and event ordering using authorized clear fixtures.
- Bound source resolution, redirects, fetches, bytes, queue duration and retries. Validate every target, including nested playlist URLs, redirects and resolved addresses. Deny local services, metadata addresses and unapproved private destinations. Local fixture origins require an explicit test-only allowlist. Keep tokens, signed URLs, identifiers and content out of logs.
- Flush obsolete samples on a seek, restart decode from a usable keyframe, suppress preroll before target, and rebase both presentation clocks. Coalesce rapid scrubs. Distinguish requested rate from buffering and actual output progress. The last explicit pause or play wins, including while stalled. Fence callbacks from replaced sessions and failed starts.
- Keep transport, decode and sink progress independently observable. Use monotonic deadlines and bounded recovery. Record first post-seek presentation, maximum frame gap, audio gap, A/V offset, rebuffer duration and sanitized outcome. A successful request or advancing position alone is not playback evidence.

## Supported handshake and sources

Requests and events follow UxPlay `026f9ba` and cidermill-airplay 0.10.0. No Apple sender has been observed using them with openplayd.

1. The sender pairs with the four-digit PIN and verifies. All later traffic is encrypted. While `--direct` runs, up to 16 paired senders are remembered in memory, so their other connections verify without a PIN.
2. It may open an event connection with `POST /reverse` (reply 101), and may send `SETUP` and `RECORD` without streams. `SETUP` with streams or for mirroring goes to mirroring if that is enabled, else it gets 501.
3. `POST /play` names a video in a binary plist or as `text/parameters`. 200 means admitted. Loading continues, and `GET /playback-info` reports the outcome.
4. `POST /rate`, `POST /scrub` and `POST /stop` reply after the player applied the change. `GET /scrub` and `GET /playback-info` report the picture last written, not a clock.
5. For a playlist with a scheme other than HTTP or HTTPS, the receiver sends `unhandledURLRequest` on the event connection. The sender answers once with `POST /action`. An answer for another sender's or an old request is refused.

| Source | Result |
| --- | --- |
| Seekable clear file over HTTP or HTTPS that FFmpeg decodes | Plays |
| Clear, complete HLS with TS or fragmented MP4 segments, separate sound, and YouTube's condensed URLs | Plays |
| Playlists supplied by the sender, with media over HTTP or HTTPS | Plays |
| AES-128 identity HLS | Clear-only by default. See [M16](../play-encrypted-hls/design.md) and [M17](../scope-hls-key-access/design.md) for opt-in, authorized VOD restrictions. |
| Other encrypted HLS, DRM, live or event playlists | Refused with an error |
| Private, loopback, link-local or metadata address, or this computer, also after a redirect, inside a playlist or by name | Refused before any connection |

Only the sender that started a video controls it. Its other connections may too. Closing the connection that sent `/play` stops the video, so nothing plays on without a sender. Another sender gets 403 for commands and 503 for `/play` until the video ends, fails or stops.

FFmpeg never reaches the network. It reads from a loopback relay with a random path for each decoder start, so a request from a replaced decoder fails. Its unfinished downloads are cancelled too, so an abandoned slow one cannot block the next decoder. A download that brings less than 4 KiB in 3 s of waiting counts as stalled and is tried again.

Playback fails 12 s after the last new picture, or up to 60 s after it while the source keeps bringing 4 KiB in 3 s. Arriving data stops extending the wait once the decoder holds all the pictures it can, so a blocked display still fails after 12 s. It also does not count after a failure until a second of video was shown, so a source that keeps failing cannot use the longer limit. FFmpeg's early request for the next HLS segment is turned off, because the relay answers only with whole segments and FFmpeg showed nothing until that answer came.

Pictures and sound are written by one thread that first drops the old decoder, which is why late output cannot appear after a seek, replacement or stop.

## Verification and rollout

Use an isolated sender and origin on loopback with generated moving pictures carrying frame numbers and timestamped audio markers. Drive the real receiver through its public control path and real decoder into offscreen video and silent audio sinks. Validate the detector with injected frozen output, audio-only advance and intentional pauses. No Mac window, capture, focus change, audible sound, LAN advertisement or external network in automated checks. Keep the real YouTube run separately opt-in, anonymous and headless where feasible. A blocked route is not a pass. Preserve existing physical YouTube criteria and report actual iPhone output separately for each route. Stage side by side, never interrupt active playback or advertise duplicate receivers, and retain the working receiver for rollback.
