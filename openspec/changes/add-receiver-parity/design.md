## Context

Compare behavior with [UxPlay v1.73.7, uxplay.cpp](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp#L863-L969). The options below identify comparable tests, not aliases to implement. Follow the [source and license rules](../migrate-uxplay-to-rust/design.md) before adopting any code or dependency.

| Task | Reference behavior | Proposed openplayd boundary |
| --- | --- | --- |
| 11.1 | `-pin`, `-reg`, `-key` | `auth` owns trusted identities, `native` still authorizes each connection using M8. |
| 11.2 | Audio-only ALAC, `-as` | `discovery` and `native` negotiate a distinct route. `media` reuses the M4 clock, reorder and flush logic. `output` owns the selected sink. |
| 11.3 | `-ca`, `-md` | Bound the sender body before decoding. Publish one in-memory snapshot per active track rather than files or polling a URL. |
| 11.4 | `-vol`, `-db`, native volume requests | Route parsed commands from `mirror`, `direct` and music to one session gain stage before the audio sink. Do not change the host mixer. |
| 11.5 | `-s`, `-fps`, `-fs`, `-f`, `-r`, `-vd`, `-vs`, `-h265`, `-vsync` | `config` validates typed profiles. `discovery`, `/info`, `direct` and `output` consume the same resolved capabilities. |

## Decisions

- **Trust is not a session.** Keep the [M8 grant rules](../implement-m8-pairing/specs/pairing-provider/spec.md). Store only provider-supported identity material and registration records in a private, versioned store. Use an OS credential facility or equivalent provider-backed protection for secrets, not a predictable device identifier. Require explicit initialization and serialized atomic updates. If the provider cannot securely restore or revoke registrations, block persistence rather than invent a protocol. PINs stay on the operator terminal only.
- **Select routes explicitly.** Preserve the existing [M9 mirror defaults](../implement-m9-mirroring/specs/mirror-session/spec.md) when new options are absent. Scope M9's fixed display and exclusive feature-bit scenarios to that legacy configuration when integrating. A mirror compatibility bit is not proof of standalone music. Test advertised records, `/info` and actual accepted routes together. Never start a second output owner to accommodate a conflicting request.
- **Separate track, connection and output lifetimes.** Reject stale owner events. Invalidate artwork at a track boundary, not on every pause. Keep volume across seeks within the same session but reset it between senders. Enforce the existing [direct playback](../implement-direct-airplay-playback/specs/direct-airplay/spec.md) recovery limits at every supported profile.
- **Keep the phone optional.** A local authenticated controller may consume typed capabilities, applied settings, current track and session gain. Distinguish unsupported from unavailable and from a genuine zero. Scope artwork access to the current track. Never expose pairing material. This is a boundary for a future AOC Media integration, not a new network API. Playback must work without the app.

## Risks and rollback

Sender support varies by route. Report actual negotiated format separately from requested settings. Limit image decoding, stream queues and profile memory before allocating. A higher resolution cannot silently enlarge existing byte budgets. A rejected profile must leave the last working configuration usable.

Ship each task behind its own explicit enablement or the corresponding opt-in route. To roll back, disable the new options and restart the receiver when idle. Do not auto-delete registrations or read them in ephemeral mode. Offer a separate explicit forget operation. For physical trials, use one receiver at a time, record previous settings and restore the previous service and outputs afterwards. No unattended switch on the Dell.

## Proposed Dell controller boundary (v1)

This is a coordination target for AOC Media and the Sean TV agent, **not an existing API**. The app talks to its authenticated controller, never directly to the receiver. The agent continues to use its existing UxPlay path when no receiver socket is configured. An unhealthy configured socket means unavailable, not permission to start a different receiver.

- **Transport:** explicitly configured Unix socket only, private directory (0700), socket (0600), same-UID checks on both ends. One UTF-8 JSON line per direction per connection, at most 32 KiB each, two-second deadline. Reject malformed and oversized messages. Never include PINs, keys, sender addresses, device IDs or media URLs.
- **Request:** `{"version":1,"action":"status"}`. Reserve `play`, `pause`, `seek` (absolute `positionMs`) and `stop` with a required `sessionId`. Offer none until each command is proven consistent with the sender. Operator-only `forget` requires a non-reusable `trustId`. Compare the target and apply the action atomically against the current owner. Never act on a stale request.
- **Reply:** `version: 1`, `ok`, fresh `status` and, on failure, `error` (`stale_session`, `not_allowed`, `out_of_range` or `unavailable`). Acknowledge only applied changes. Omit optional groups as a whole to meet the size bound. Accept additive fields, disable controls on unknown states or missing fresh status.
- **Status:** `implementation: openplayd`, actual advertised `name` only while registered, `readiness` (`starting`, `ready`, `stopped`, `failed`) and `capabilities` keyed by `mirror`, `direct`, `audio`, `metadata`, `artwork`, `senderGain`, `trust`, `videoProfiles`. Use `available` or `unavailable`, omit unsupported keys. Ready requires a bound listener, active advertisement and usable selected outputs.
- **Session:** omit when idle. Otherwise include a fresh opaque `id`, `mode` (`mirror`, `direct`, `audio`), actual `state` (`loading`, `playing`, `paused`, `buffering`, `seeking`, `ended`, `failed`) and a list of currently safe `controls` (initially empty). Omit unobserved phases, unknown `positionMs`, `durationMs` and unavailable details. Use only closed error categories, never raw player output.
- **Optional groups:** `session.track` carries consented title, artist, album and an opaque current `artworkId`, never image bytes in v1. `session.gain` is read-only, with `muted` and `percent` (0 if muted, otherwise round `100 × 10^(dB/20)`). `trust.registrations` contains operator-only opaque IDs and local labels. `video` lists profiles with dimensions, fps, codec and availability, and distinguishes requested and applied profiles.

Cross-check both sides with the same JSON fixtures: missing socket configuration, idle, playback, expired status, unknown capability, absent track, stale action after reconnect and denied forget. Demonstrate that no unsupported action is offered and no stale action reaches the next sender. A mock response does not qualify the live integration.
