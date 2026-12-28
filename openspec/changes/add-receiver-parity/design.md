## Context

Compare behavior with [UxPlay v1.73.7, uxplay.cpp](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp#L863-L969). The options below identify comparable tests, not aliases to implement. Follow the [source and license rules](../migrate-uxplay-to-rust/design.md) before adopting any code or dependency.

| Task | Reference behavior | Proposed openplayd boundary |
| --- | --- | --- |
| 11.1 | `-pin`, `-reg`, `-key` | `auth` owns trusted identities, `native` still authorizes each connection using M8. |
| 11.2 | Audio-only ALAC, `-as` | `discovery` and `native` negotiate a distinct route. `media` reuses the M4 clock, reorder and flush logic. `output` owns the selected sink. |
| 11.3 | `-ca`, `-md` | Bound the sender body before decoding. Publish one in-memory snapshot per active track rather than files or polling a URL. |
| 11.4 | `-vol`, `-db`, native volume requests | Route parsed commands from `mirror`, `direct` and music to one session gain stage before the audio sink. Do not change the host mixer. |
| 11.5 | `-s`, `-fps`, `-fs`, `-f`, `-r`, `-vd`, `-vs`, `-h265`, `-vsync` | `config` validates typed profiles. `discovery`, `/info`, `direct` and `output` consume the same resolved capabilities. |

## Implementation plan

```mermaid
flowchart LR
    S[iPhone or Mac sender] -->|AirPlay| R[openplayd on the Dell]
    R -->|Video or music artwork| D[Selected monitor]
    R -->|PCM after session gain| P[Selected speakers]
    R <-->|Private Unix socket| A[Sean TV agent]
    A <-->|Authenticated status and commands| C[Sean TV controller]
    C <-->|Authenticated API| I[AOC Media remote]
```

The iPhone can be both sender and remote. They have different lifetimes. No audio or video travels through AOC Media, and its poll loop is not a playback heartbeat. Closing the remote must not disconnect a still-active AirPlay sender. If the sender itself stops streaming, ordinary receiver teardown still applies.

### 11.1 Pair once, verify on every connection

Today `src/auth/native.rs` generates a fresh `ReceiverIdentity` and `Pairing::with_memory` retains senders only within the process. Add a provider-backed registration store and load the identity **before** constructing the discovery record. After successful enrollment, atomically commit the registration before reporting that it will survive a restart. On reconnect look up the sender's verification record, require fresh provider verification and issue a new grant. Revoke by opaque registration handle, invalidate pending attempts and stop that sender's active output.

**Proposed Dell location:** the receiver user's systemd state directory, `StateDirectory=openplayd` with `StateDirectoryMode=0700` and `UMask=0077`. Store the versioned registry at `%S/openplayd/pairings.json` (normally `~/.local/state/openplayd/pairings.json`, mode `0600`). This is persistent VM state outside the release directory. Use the service's resolved state path, not the SSH operator's home or the temporary socket directory. The file holds sender verification records, opaque handles, local labels and a reference to the receiver identity. The receiver's private key belongs in a reviewed OS or provider credential store accessible to the service after restart, **not in the JSON file**. If that facility is unavailable, block persistent mode. Do not create a weaker fallback.

AOC Media lists local labels and requests revocation through the controller. It never reads this file. The app's own controller token is separate from AirPlay trust. Disconnecting the remote does not revoke AirPlay senders, and forgetting a sender does not unpair the remote.

### 11.2 Standalone lossless music

Add an audio-only route beside `mirror` and `direct` in `src/native.rs`. Advertise ALAC only after validating the requested sound output. Bind the negotiated stream to the M8 owner, reorder packets with the audio clock, decode with a reviewed ALAC decoder and compare PCM before gain. Deliver timestamped PCM to the selected audio output without a video clock, blank player window or lossy re-encode. Report `mode: audio` independently of the presence of metadata. AOC Media displays music playback even if the sender supplies no title or cover.

### 11.3 Album art is not a YouTube thumbnail

The pinned UxPlay reference's YouTube restriction concerns direct HLS video. Its audio-only route can receive album art separately. In M10, parse inline artwork and track text only on the authorized music route. Tag each decode with owner and track generation. Render the latest valid cover on the selected TV when enabled, or a neutral placeholder when absent. V1 gives AOC Media title, artist, album and an optional opaque reference. A future bounded image transport needs a separate review. Do not extract thumbnails from direct video or mirroring.

### 11.4 Apply the sender's level once

Replace the constant volume replies and ignored writes in `src/mirror/mod.rs` and `src/direct/session.rs` with a shared typed handler, reused by standalone music. Validate the owner, parse the request, apply the session ceiling and commit one gain setting at the PCM output boundary. Muting emits silence without stopping the clock. Read back the committed value. AOC Media displays it read-only, independently of the existing Pebble and monitor sliders.

### 11.5 Resolve the video profile before advertising

Resolve operator preferences in `src/config.rs` against decoder and display capabilities. Pass the result to discovery and mirror negotiation, `src/direct/decoder.rs` for direct output geometry and cadence, and `src/output/player.rs` for presentation. Apply delay on the playout timeline rather than by sleeping in the request handler. Publish supported profiles, requested ID and actual applied ID separately. AOC Media labels the applied format, not a requested ceiling or a measured frame rate inferred from a profile. Defer live profile switching until reconfiguration can preserve the active session.

### 11.6 Observe without owning playback

Build the read-only status path first. Publish bounded snapshots from the current owner, not from service liveness alone. For direct video, derive state from `src/direct/player.rs` phase, playback intent and actual advancement. A pause is not buffering. A new connection must not reuse its predecessor's ID. Keep socket I/O outside playback locks. For commands use the same serialized check-and-apply boundary as `Stage` in `src/direct/session.rs`. Keep commands unavailable until sender and receiver state agree after applying them. The companion app change is `sean-tv-control/openspec/changes/integrate-openplayd-receiver`, with shared examples in `internal/model/testdata/receiver` there.

## Decisions

- **Trust is not a session.** Keep the [M8 grant rules](../implement-m8-pairing/specs/pairing-provider/spec.md). Store only provider-supported identity material and registration records in a private, versioned store. Use an OS credential facility or equivalent provider-backed protection for secrets, not a predictable device identifier. Require explicit initialization and serialized atomic updates. If the provider cannot securely restore or revoke registrations, block persistence rather than invent a protocol. PINs stay on the operator terminal only.
- **Select routes explicitly.** Preserve the existing [M9 mirror defaults](../implement-m9-mirroring/specs/mirror-session/spec.md) when new options are absent. Scope M9's fixed display and exclusive feature-bit scenarios to that legacy configuration when integrating. A mirror compatibility bit is not proof of standalone music. Test advertised records, `/info` and actual accepted routes together. Never start a second output owner to accommodate a conflicting request.
- **Separate track, connection and output lifetimes.** Reject stale owner events. Invalidate artwork at a track boundary, not on every pause. Keep volume across seeks within the same session but reset it between senders. Enforce the existing [direct playback](../implement-direct-airplay-playback/specs/direct-airplay/spec.md) recovery limits at every supported profile.
- **Keep the remote optional.** Local status consumers must never gate playback. The authenticated phone app uses the existing controller API, not a new public receiver endpoint.

## Risks and rollback

Sender support varies by route. Report actual negotiated format separately from requested settings. Limit image decoding, stream queues and profile memory before allocating. A higher resolution cannot silently enlarge existing byte budgets. A rejected profile must leave the last working configuration usable.

Ship each task behind its own explicit enablement or the corresponding opt-in route. To roll back, disable the new options and restart the receiver when idle. Do not auto-delete registrations or read them in ephemeral mode. Offer a separate explicit forget operation. For physical trials, use one receiver at a time, record previous settings and restore the previous service and outputs afterwards. No unattended switch on the Dell.

## Proposed Dell controller boundary (v1)

This is a coordination target for AOC Media and the Sean TV agent, **not an existing API**. The app talks to its authenticated controller, never directly to the receiver. The agent continues to use its existing UxPlay path when no receiver socket is configured. An unhealthy configured socket means unavailable, not permission to start a different receiver.

- **Transport:** explicitly configured Unix socket only, private directory (0700), socket (0600), same-UID checks on both ends. One UTF-8 JSON line per direction per connection, at most 32 KiB each, two-second deadline. Reject malformed and oversized messages. Never include PINs, keys, sender addresses, device IDs or media URLs.
- **Request:** `{"version":1,"action":"status"}`. Reserve `play`, `pause`, `seek` (absolute `positionMs`) and `stop` with a required `sessionId`. Offer none until each command is proven consistent with the sender. Operator-only `forget` requires a non-reusable `trustId`. Compare the target and apply the action atomically against the current owner. Never act on a stale request.
- **Reply:** `version: 1`, `ok`, fresh `status` and, on failure, `error` (`stale_session`, `not_allowed`, `out_of_range` or `unavailable`). Acknowledge only applied changes. Omit optional groups as a whole to meet the size bound. Accept additive fields, disable controls on unknown states or missing fresh status.
- **Status:** `implementation: openplayd`, actual advertised `name` only while registered, `readiness` (`starting`, `ready`, `stopped`, `failed`) and `capabilities` keyed by `mirror`, `direct`, `audio`, `metadata`, `artwork`, `senderGain`, `trust`, `videoProfiles`. Use `available` or `unavailable`, omit unsupported keys. Ready requires a bound listener, active advertisement, usable selected outputs and both `name` and `implementation` in the reply.
- **Session:** omit when idle. Otherwise include a fresh opaque `id`, `mode` (`mirror`, `direct`, `audio`), actual `state` (`loading`, `playing`, `paused`, `buffering`, `seeking`, `ended`, `failed`) and a list of currently safe `controls` (initially empty). Omit unobserved phases, unknown `positionMs`, `durationMs` and unavailable details. Include `session.error` only when `state` is `failed`. Use only closed error categories, never raw player output.
- **Optional groups:** `session.track` carries consented title, artist, album and an opaque current `artworkId`, never image bytes in v1. `session.gain` is read-only, with `muted` and `percent` (0 if muted, otherwise round `100 × 10^(dB/20)`). `trust.registrations` contains operator-only opaque IDs and local labels. `video` lists profiles with dimensions, fps, codec and availability, and distinguishes requested and applied profiles.

Cross-check both sides with the same JSON fixtures: missing socket configuration, idle, playback, expired status, unknown capability, absent track, stale action after reconnect and denied forget. Demonstrate that no unsupported action is offered and no stale action reaches the next sender. A mock response does not qualify the live integration.
