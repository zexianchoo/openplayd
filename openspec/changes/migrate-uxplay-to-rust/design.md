## Context

Reference: [FDH2/UxPlay v1.73.7](https://github.com/FDH2/UxPlay/tree/df67c212a433cf6dda3676dd40c097900d24e645), commit `df67c212a433cf6dda3676dd40c097900d24e645`. This is a frozen 1.73-series baseline, not a moving branch. Compare an unmodified build outside this repo. Record compiler, flags, OS, plugins and sender version. Rebaseline only in a reviewed change with before/after results.

The current Rust code replaces openplayd's Go probe, not upstream C. Only `src/main.rs`, `src/lib.rs`, `src/rtsp.rs` and their tests exist at the start. All other Rust paths below are proposed under `src/`. A row means responsibility, **not** a promise to copy a file or its implementation bugs.

## Goals / Non-Goals

Preserve sender-visible semantics for supported flows and make cleanup, time and error paths deterministic. Keep the Rust core testable without a display, network multicast or native codecs. Do not port generated parsers, foreign thread shims, protected content handling or every CLI switch. CLI compatibility and feature negotiation are separate decisions.

## Decisions

### Source map and order

Paths are relative to the pinned tree. C files include their companion headers. The last column identifies the gate in [testing.md](testing.md).

| Slice | Upstream source | Rust destination and migration technique | Gate |
|---|---|---|---|
| M0 | `uxplay.cpp`, `lib/logger.c`, `lib/global.h` | `main.rs`, `config.rs`, `diagnostics.rs`: parse immutable config once, inject logger and capability set. Replace globals with per-process or per-session owners. Inventory CLI defaults before accepting aliases. | T0 |
| M1 | `lib/byteutils.c`, `utils.c`, `compat.c`, `netutils.c`, `threads.h`, `sockets.h` (all under `lib/`) | `wire.rs`, `transport/`: checked slices, explicit endian conversion, `Result`, standard sockets, deadlines and join handles. Replace OS shims rather than binding them. | T1 |
| M1 | `lib/httpd.c`, `lib/http_request.c`, `lib/http_response.c`, `lib/llhttp/*` | Split current `lib.rs` framing from `rtsp.rs` parsing into `control/{frame,request,response}.rs`. Keep a bounded incremental reader and typed method/target. Separate HTTP from RTSP dispatch. Do not translate generated llhttp. | T1 |
| M2 | `lib/dnssd.c`, `lib/dnssdint.h` | `discovery/`: delegate to the [opt-in discovery change](../add-receiver-discovery/design.md). A registration guard owns records, not a client thread. | T2 |
| M3 | `lib/raop.c`, `lib/raop.h`, `lib/raop_handlers.h`, `lib/stream.h` | `session/{state,events,registry}.rs`: turn callback table into a reducer plus bounded effect queue. Map connection IDs to session owners, not process globals. | T3 |
| M3 | `lib/pairing.c`, `lib/srp.c`, `lib/crypto.c` | `auth/`: define provider interface, typed success/denial and expiry. Use reviewed compatible implementations and synthetic providers for tests. No custom primitive port or secrets in fixtures. | T3 |
| Excluded | `lib/fairplay_playfair.c`, `lib/fairplay.h`, `lib/playfair/*` | No translation or linking. Mark unsupported flows unavailable. Record blocked sender scenarios instead of inferring working mirroring from a test provider. | T3 |
| M4 | `lib/raop_ntp.c`, `lib/raop_rtp.c`, `lib/raop_buffer.c` | `media/{clock,rtp,jitter,audio}.rs`: separate transport, timestamp reconstruction and bounded reordering. Inject a monotonic clock. Emit owned encoded audio packets before adding decoding. | T4 |
| M5 | `lib/raop_rtp_mirror.c`, `lib/mirror_buffer.c` | `media/{mirror,video}.rs`: frame supported clear test streams, model codec/config changes and discontinuities. Keep unavailable input modes disabled. | T5 |
| M5 | `renderers/audio_renderer.c`, `renderers/video_renderer.c` | `output/{mod,null,gstreamer}.rs`: test a null sink first, then use an optional Rust GStreamer binding. Route bus errors back as events. Native media libraries stay behind this boundary. | T5 |
| M6 | `lib/http_handlers.h`, `lib/airplay_video.c`, `lib/fcup_request.h` | `playback/{controller,playlist,store}.rs`: scope request IDs, URI tables and playback state to a session. Separate HLS control from mirroring. Start with owned local media fixtures. | T6 |
| Deferred | `renderers/mux_renderer.c`, `renderers/x_display_fix.h` | Recording and X-specific display workarounds require separate proposals and platform tests. Do not advertise or silently accept unsupported options. | T7 |

### One slice per pull request

1. Pick a source row, list the externally visible inputs, responses, state changes and failure paths. Record per-file copyright, license, revision and any adaptation in a provenance ledger. Preserve applicable notices, modification dates and GPL obligations. Check binding and plugin licenses independently.
2. Write the failing Rust contract test first. Capture a normalized upstream result for comparable cases. When upstream is unavailable, label the case specification-only. Do not copy production data into Git.
3. Implement the smallest Rust component behind a trait or pure function. Replace raw pointer plus length with borrowed slices during parsing, then owned buffers across threads. No borrowed frame survives the next read. Replace integer error sentinels with typed errors mapped once at the protocol boundary.
4. Run headless replay, then opt-in backend or device tests where applicable. Review intentional differences, attach evidence, and only then enable that capability. Do not build a second in-process C path or silently fall back to upstream.

### State, callbacks and cleanup

Internal state: `Connected -> Authorizing -> Ready -> Streaming <-> Paused`. Any live state can enter `Closing -> Closed`. Discovery belongs to the listener. Queries such as OPTIONS do not mutate a session. A successful policy decision is required for Ready. An invalid transition produces an explicit error without allocating a renderer. This is an internal model, not a claim that every sender emits the same method sequence.

#### M3 adapter boundary (#4)

The isolated `session::Registry` takes a connection limit and an authorization timeout. Each admission gets a fresh handle, a nonblocking `auth::Provider` and a `Shutdown` adapter. Drive `advance_to` with monotonic elapsed time before dispatch and while idle. It polls pending attempts after `Authorize`. Timeout takes precedence over a result at the deadline. A denial, an already expired decision or the expiry of a live grant closes only that owner.

Capture a `Ticket` when starting work. A completion must match both the admission and the flush generation. Each owner queues at most 16 effects and 16 KiB of owned completion data. These are internal limits, not RTSP body allowances. Flush replaces pending effects with a reset to the desired state. Effects are requests, not playback acknowledgments. Stop and EOF bypass the queue. Call `shutdown` explicitly to observe cleanup errors.

M1 (#2) is not integrated here. A future transport adapter must associate the admitted connection with its handle, route EOF and cancellation, drive deadlines, and supply reader, writer and worker shutdown hooks. This does not add wire methods. The M3 rows above are a responsibility map only: the modules and synthetic policy fixtures are original GPL-3.0-only Rust, with no upstream source adaptation or new dependency. No real provider has been selected or reviewed. Review its provenance and rerun T3 before enabling one.

#### Callback mapping

| C callback family in `lib/raop.h` | Rust contract | Invariant |
|---|---|---|
| `conn_init`, `conn_reset`, `conn_destroy` | `Session::step(event) -> effects` | One owner, teardown idempotent even when EOF and timeout race |
| `audio_process`, `video_process`, `video_set_codec` | `MediaEvent::{Audio,Video,Format}` with generation and timestamp | Format precedes frames. A stale generation never reaches output |
| `audio_flush`, `video_flush`, `video_reset` | `Flush` increments generation, clears queues and resets timing | Reject late completions before resuming |
| `video_pause`, `video_resume`, `audio_set_volume` | `PlaybackCommand` and acknowledged sink state | A failed sink command cannot report success |
| `on_video_play`, `on_video_scrub`, `on_video_rate`, `on_video_stop`, `on_video_acquire_playback_info` | `PlaybackController` with snapshot queries | Report acknowledged position and rate, not pending intent |

Start with bounded synchronous workers. One session owner serializes transitions. Transport workers enqueue owned events, never call a renderer while holding a registry lock. Keep cancellation independent of full media queues. Bound queues by bytes and count, reject oversized inputs, count late drops, and resynchronize video at a decodable boundary after loss. On close, reject new work, cancel readers, unblock pending writes, stop the sink, join workers, then release the registry slot. Use explicit shutdown for fallible operations and Drop as a final safeguard.

## Risks / Trade-offs

- Upstream responses can differ by platform. Normalize ephemeral values only, never statuses or packet order. A safer rejection may be an approved divergence.
- A native backend improves codec coverage but adds packaging work. Keep headless CI mandatory and certify each OS/backend pair separately.
- A real sender may require an unsupported provider. This blocks the corresponding feature claim, not isolated packet and renderer tests.

## Migration Plan

Land M0 then M1. M2 and M3 can proceed independently after M1. M4 depends on M3. M5 depends on M4 for clock and sink contracts. M6 depends on M3 and M5. M7 requires T0–T6 evidence for every claimed feature. Each milestone is reversible: disable its advertised capability, revert its integration commit, rerun the previous fixture set and verify default loopback operation. No persistent format changes are planned.
