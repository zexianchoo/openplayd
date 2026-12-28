## Context

Compare behavior with the [pinned UxPlay v1.73.7 CLI](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp#L863-L969). This milestone is one part of the [full inventory](../migrate-uxplay-to-rust/parity.md). Follow the [source and license rules](../migrate-uxplay-to-rust/design.md) before adopting any code or dependency.

## Implementation plan

The public Rust crate owns receiver behavior. The standalone CLI parses flags and configuration, constructs typed library settings, selects providers and sinks, and translates process signals into shutdown. Other Rust callers use the same API without launching the executable or parsing terminal output. Keep process policy out of the library.

```mermaid
flowchart LR
    C[Standalone CLI] --> L[openplayd Rust library]
    H[Rust caller] --> L
    S[AirPlay sender] -->|Negotiated media| L
    L --> A[Audio sink]
    L --> V[Video or artwork sink]
    L --> T[Optional trust store]
```

### 11.1 Pair once, verify on every connection

The default `src/auth/native.rs` generates a fresh `ReceiverIdentity` and `Pairing::with_memory` retains senders only within the process. The [11.1 implementation](trust.md) adds a provider-backed registration store. Load the identity before creating discovery records. Commit each verified enrollment atomically before reporting durable success. On reconnect, verify against that registration and issue a fresh [M8 grant](../implement-m8-pairing/specs/pairing-provider/spec.md). Revocation invalidates pending attempts and stops that sender's active output. Never derive trust from a display name or network address.

Accept an explicit private store from the caller. In persistent mode the Linux CLI uses `$XDG_STATE_HOME/openplayd/pairings.json` (default `~/.local/state/openplayd/pairings.json`), with an owner-only directory (0700) and file (0600). Use equivalent private per-user state elsewhere. The versioned registry holds sender verification records, opaque handles and a reference to the receiver identity. Keep the receiver private key in a reviewed OS or provider credential store, not in the JSON file. If protection is unavailable, refuse persistent mode. Open no file by default.

### 11.2 Standalone lossless music

Add an audio-only route alongside `mirror` and `direct` in `src/native.rs`. Advertise ALAC only after validating the selected sink. Bind the stream to its authorized owner, reuse M4 timing and packet reordering, then decode with a reviewed ALAC decoder. Compare PCM before gain. Deliver timestamped PCM to the sink without a video clock, player window or lossy re-encode. Distinguish this path from mirrored AAC-ELD and from unsupported buffered audio. Metadata is optional.

### 11.3 Now playing and album artwork

The reference's YouTube restriction concerns direct HLS video. Standalone music can receive inline cover art and track text separately. Bind bounded decode work to the current owner and track generation. Deliver the current cover to the selected sink and clear it when absent. Never fetch video thumbnails. File export is a separate explicit output choice in the roadmap.

### 11.4 Apply sender volume once

Replace constant volume replies and ignored writes in `src/mirror/mod.rs` and `src/direct/session.rs` with a typed handler shared with music. Validate the owner, parse the request, apply the configured ceiling and commit the gain once at the PCM sink boundary. Return the applied value. Mute emits silence without stopping the clock. Never change the host mixer.

### 11.5 Resolve video profiles before advertising

Validate typed preferences against decoder and display capabilities. Map CLI flags to those types in `src/config.rs`. Use resolved settings in discovery, mirror negotiation, `src/direct/decoder.rs` for direct geometry and cadence, and `src/output/player.rs` for presentation. Apply delay on the playout timeline, not by sleeping in request handling. Distinguish measured output from a requested ceiling.

## Integration and rollback

Preserve [M9 defaults](../implement-m9-mirroring/specs/mirror-session/spec.md) without new options. Test advertisements, `/info` and accepted streams together. Retain the [direct playback recovery limits](../implement-direct-airplay-playback/specs/direct-airplay/spec.md) at each supported profile. Reject unsupported profiles before allocating output. Bound image, stream and playback memory separately.

Exercise the same owned fixtures through a separate Rust consumer and the CLI. Test disabled capabilities and teardown. Disable new options to revert to existing behavior. Do not delete registrations or read them in ephemeral mode. Require an explicit forget operation.
