# Working on openplayd

Read [CONTRIBUTING.md](CONTRIBUTING.md) and the relevant OpenSpec before editing. This is an independent GPL-3.0-only Rust rewrite of UxPlay. The default daemon is a loopback RTSP probe. Opt-in clear RTP is not Apple screen mirroring, and `--direct` has no Apple device evidence. Never present proposed features as available.

## Repository map

Keep one row per direct child of `src/`, `tests/`, `scripts/`, `.github/workflows/` and per active OpenSpec change or capability. Group nested files by their top-level directory. Describe responsibilities, not history.

| Path | Responsibility |
| --- | --- |
| `src/export/` | Unix operator settings, authorized bounded workers, MP4, elementary dumps, loopback RTP, atomic private track and session snapshots |
| `tests/export/` | Independent public export tests and manual silent FFmpeg decode of generated fixtures |
| `src/ingress.rs` | Loopback publisher CLI arguments, public ingress startup and binary stdout |
| `scripts/soak_ingress.py` | Repeated publication, daemon memory and teardown timing |
| `scripts/check_youtube.py` | Manual anonymous YouTube player to local audio/video relay check |
| `scripts/check_continuity.py` | Seek, rebuffer and freeze cases on generated clips, judged from the pictures and sound that come out. `--self-test` needs only Python |
| `scripts/continuity/` | Marked clip generator, loopback fault origin, output-only detector, headless Chrome reference player and the player that drives the receiver for that check |
| `tests/continuity.rs` | Driver for that check, not a test by itself. Joins the direct receiver to a simulated paired sender on loopback and reports every picture and sound, needs `--features direct` |
| `scripts/check_youtube_playback.py` | Manual anonymous seek, scrub, outage and next-film check inside the YouTube web player, never in CI and never evidence for the receiver |
| `openspec/changes/play-encrypted-hls/` | M16: Opt-in encrypted HLS playback and T16 evidence |
| `openspec/changes/scope-hls-key-access/` | M17: Session-bound HLS access and T17 evidence |
| `openspec/changes/make-airplay-pin-opt-in/` | M18: Opt-in AirPlay PIN and T18 evidence |
| `openspec/changes/tune-receiver-lifecycle/` | M20: Receiver lifecycle tuning and matched T20 evidence |
| `openspec/changes/expose-receiver-metrics/` | M19: Receiver metrics and Prometheus and T19 evidence |
| `openspec/changes/implement-direct-airplay-playback/` | Direct video receiver contract and evidence, and local seek, buffering and freeze qualification |
| `openspec/changes/qualify-youtube-playback/` | Browser relay versus physical YouTube AirPlay acceptance |
| `scripts/check_ingress.py` | Independent FFmpeg fidelity checks and shared bounded in-memory RTSP publisher |
| `tests/ingress.rs` | RTSP negotiation, media and repeated session teardown |
| `openspec/changes/integrate-receiver-runtime/` | Integration and runtime qualification gates |
| `src/native.rs` | Opt-in native connections: admits, pairs, encrypts and expires one session per socket. Serves `/info`, and dispatches only explicitly enabled mirror, direct and standalone music routes |
| `src/direct/` | Videos by URL, including opt-in authorized AES-128 identity HLS, behind `direct`: address policy, bounded fetches, HLS variant and audio-language selection, loopback relay, FFmpeg decoding, playback engine and the owning sender's requests. Enabled only by `--direct` |
| `tests/direct/` | Generated encrypted HLS VOD through paired control and FFmpeg to memory, key rotation, expiry and seek comparisons against clear output |
| `tests/direct.rs` | Videos by URL through the public receiver with paired loopback control, live scrape and sink comparison, generated audio languages, owner transitions, feedback and real FFmpeg into memory, needs `--features direct` and `ffmpeg` with libx264. One manual `ffplay` run with SDL's dummy drivers |
| `src/music/` | Standalone 44.1 kHz stereo ALAC behind `discovery,mirroring`: verified setup, peer-bound realtime RTP, audio-clock playout and sink hooks. Enabled only by `--music --bind IP:PORT --sound [DEVICE] [--artwork]` or `Receiver::with_music` |
| `src/mirror/` | Paired mirror negotiation, bounded frame reports and authorized optional export taps. Timing, sender gain and routing for sound and picture |
| `tests/native.rs` | Paired loopback control, mirror, gain, music and Unix export acceptance checks |
| `tests/now_playing.rs` | Public artwork sink and grant teardown with synthetic loopback bodies and a memory display, needs `--features artwork` |
| `tests/eld_tones.bin` | Synthetic AAC-ELD tones, 12 length-prefixed frames shared by the decoder and session tests |
| `scripts/check_player_delay.py` | Manual, unseen and silent timing of both `ffplay` processes and first PCM frame check with the arguments in `src/output/player.rs`, never in CI. Needs macOS or Linux, `ffmpeg`, libx264 and SDL 2 |
| `scripts/check_pairing.py` | Manual pairing check with an independent client, never in CI because it advertises on an interface |
| `src/main.rs` | Standalone CLI dispatch, explicit media and metrics exports, output and receiver lifecycle |
| `src/telemetry.rs` | Receiver-scoped counters, snapshots and Prometheus text |
| `src/telemetry/` | Optional bounded loopback HTTP exporter and socket tests |
| `tests/metrics_cli.rs` | Process-level scrape, opt-in and cleanup checks |
| `tests/telemetry.rs` | Public receiver lifecycle and aggregate privacy tests |
| `src/receiver.rs` | Public validated listeners and finite clear ingress, explicit bind, effective capabilities, bounded admission, transport outcomes and shutdown |
| `src/lib.rs` | Library exports and per-connection entry point |
| `tests/control.rs` | Loopback integration tests using ephemeral ports and informational CLI checks |
| `scripts/try_mirror.sh` | Checks a Debian Wayland machine, then runs `--mirror --sound` in the terminal. Refuses to start beside UxPlay, never stops it, and starts it again with `back` |
| `scripts/ffplay_fullscreen.sh` | Packed as `bin/ffplay` in the Debian trial, makes only the video player fill the screen |
| `scripts/check_debian_bundle.sh` | Runs the packed Debian build and `try_mirror.sh` in a container without a network, needs Docker |
| `scripts/check_agents.py` | Check that this map matches tracked paths |
| `.github/workflows/test.yml` | Three-platform builds, probe lifecycle, short PCM soak, continuity harness self-test, feature checks and the Debian 13 trial artifact |
| `openspec/specs/rtsp-control/` | Current wire contract |
| `openspec/changes/add-receiver-discovery/` | Proposed opt-in LAN registration and withdrawal |
| `openspec/changes/add-receiver-parity/` | M10 contracts for persistent trust, standalone ALAC, artwork, session volume and video profiles, with separate T10 device checks |
| `openspec/changes/configure-receiver-access/` | M11 configuration, identity, port allocation, discovery and admission contracts and offline evidence |
| `src/access/` | Public receiver identity policies, port leases, per-connection admission, provider-scoped DNS-SD records and Unix beacon handoff |
| `tests/access.rs` | Public M11 contracts with synthetic identity, bind, discovery and trust providers, plus temporary beacon files |
| `openspec/changes/configure-media-output/` | M12: Sink selection, latency, gain curves, decoder and display behavior |
| `openspec/changes/complete-playback-policies/` | M13 contracts and local evidence: HLS selection, owner changes, feedback recovery and desktop lifecycle |
| `openspec/changes/export-receiver-media/` | M14 opt-in exports, test gates and evidence for owned clear media |
| `openspec/changes/qualify-receiver-e2e/` | M15: Public receiver lifecycle, independent entry points, upstream comparisons, device journeys and release evidence |
| `openspec/changes/add-three-platform-ci/` | Native executable checks and hosted CI budget |
| `openspec/changes/migrate-uxplay-to-rust/` | C/C++ source mapping, milestones, test gates and evidence format |
| `src/config/` | CLI receiver startup and precedence, simulation and validated media routing and gain settings |
| `src/config.rs` | Default loopback, opt-in discovery and separate native, mirror and direct argument parsing, media policies, capability and admission limits, CLI tests |
| `src/diagnostics.rs` | Help and version on stdout, closed set of process, worker, native, mirror, music and direct diagnostics on stderr |
| `tests/fixtures/` | Owned synthetic inputs and the independent public Rust consumer in `m15/consumer/` |
| `scripts/compare_m0.py` | T0 process comparison against the synthetic lifecycle specification |
| `scripts/e2e/` | T19–20 receiver response, scrape and lifecycle measurements, T15 loopback sender for CLI and public consumer, clear PCM and decoded picture controls, pinned observation comparison and per-claim evidence checks. Never operates devices or the upstream service |
| `openspec/changes/implement-m0-reference/` | M0 task contracts for source mapping, reference comparison and startup diagnostics |
| `src/control/` | Bounded framing, bodyless RTSP parsing, method dispatch, response encoding and a separate native pairing request parser with opt-in private DACP headers |
| `src/transport/` | TCP deadlines, chunk replay, clear RTSP ingress, H.264 RTP depacketization and native plaintext control with an encryption handover |
| `src/wire.rs` | Checked borrowed byte reads and network-order integer decoding |
| `openspec/changes/implement-m1-transport/` | Task-specific bounded reader, RTSP dispatch and body policy contracts with T1 evidence |
| `src/discovery/` | Opt-in listener guard, scoped DNS-SD adapter, native TXT record for pairing, opt-in mirroring, standalone ALAC or opt-in direct playback, provider-loss withdrawal and offline registration tests |
| `openspec/changes/implement-m2-discovery/` | Discovery acceptance scenarios, T2 evidence and integration boundaries |
| `src/auth/` | Expiring and revocable policy decisions, `pairing` adapter, direct's ephemeral cache, opt-in private registrations and protected identity providers, trust CLI helpers and fixed FairPlay setup replies behind `mirroring` |
| `src/session/` | Per-connection lifecycle reducer, bounded effects, session registry, shared native output ownership, generation leases, optional authenticated feedback deadlines and backend-injected desktop lifecycle, authorized paired A/V and ordered shutdown |
| `tests/pairing.rs` | Simulated T8 pairing, opt-in registration restart, revocation and management against synthetic credentials, needs `--features pairing` |
| `tests/sessions.rs` | Synthetic T3 authorization, isolation, queue and teardown fixtures |
| `openspec/changes/implement-m3-sessions/` | Session transition and authorization contracts, synthetic T3 evidence and integration limits |
| `openspec/changes/implement-m8-pairing/` | Native provider review, wire contract, integration and outstanding physical pairing evidence |
| `src/media/` | Audio clock and RTP reordering, clear frame reassembly, bounded paired playout, generation reset, and mirror video and audio packet decryption and contained AAC-ELD decoding behind `mirroring` |
| `tests/av.rs` | Paired A/V timing, native callbacks, manual wall-clock soak and authorized lifecycle tests |
| `tests/audio.rs` | Public gain and PCM checks, headless T4 synthetic audio, virtual deadlines, queue bounds and flush checks |
| `openspec/changes/implement-m4-audio/` | Task contracts and T4 evidence for audio timing, reordering and synthetic null output |
| `src/output/` | Audio clocks, routing and gain, optional artwork, checked video profiles and renderer choices, per-stream frame reports, GStreamer and ffplay adapters |
| `tests/gstreamer.rs` | Headless native PCM and video timing, backpressure, session control, failure and cleanup tests |
| `tests/t5.rs` | Deterministic synthetic flash, timing and interruption replay |
| `tests/video.rs` | Video profile limits, fragment, queue, format, recovery and sink lifecycle contracts |
| `openspec/changes/implement-m5-video/` | Clear-video, paired renderer and native PCM contracts, evidence and outstanding T5 gates |
| `src/playback/` | Session-scoped HLS playlists, cancellation, command acknowledgements and bounded local MPEG-TS output |
| `tests/hls.rs` | T6 loopback fixture server and HLS controller regression tests |
| `tests/hls_cli.rs` | Local HLS executable ordering, file confinement and rejection tests |
| `scripts/check_hls.py` | Offline FFmpeg VOD generation and independent decoded audio/video comparison |
| `openspec/changes/implement-m6-hls/` | Playlist lifecycle, playback commands, local output contracts and T6 evidence |
| `tests/soak/` | M7 loopback connection preflight and synthetic sink timing checks, not session or device evidence |
| `openspec/changes/implement-m7-release/` | M7 compatibility matrix, soak evidence and release readiness criteria |
| `openspec/changes/implement-m9-mirroring/` | Native mirror session contract, merged progress, remaining work and separate iPhone and Mac physical T9 acceptance |

`Cargo.toml` and `Cargo.lock` define the crate and dependency set. See [MAINTAINING.md](MAINTAINING.md) for release and review guidance. Issue and PR templates live under `.github/`.

## Before implementation

- Read your issue, integration prerequisites, [source map](openspec/changes/migrate-uxplay-to-rust/design.md) and [test gate](openspec/changes/migrate-uxplay-to-rust/testing.md). Use one branch/worktree per issue. Never edit a sibling worktree or publish to main from a worker.
- If a prerequisite has not landed, work on separable fixtures and interfaces first. Do not duplicate the prerequisite. Record integration blockers in the handoff.
- Keep the default listener local. No implicit multicast or external network in tests. Only the manually invoked YouTube checks may contact the public player, never in CI. Use owned clear fixtures and deterministic clocks. M16/M17 may encrypt these fixtures locally using synthetic identity keys. Do not import credentials, private captures or anything that plays protected (DRM) video. The one FairPlay exception is the [mirroring setup and key unwrap](openspec/changes/implement-m9-mirroring/design.md#fairplay-setup-and-mirror-keys).
- Check existing tests first. Add a failing regression case before fixing a bug. Keep parsing independent of sockets and rendering. Bound inputs and queues. Return errors instead of panicking on sender data.
- Credit upstream adaptations with path, revision, notices and change date. Review new dependency licenses. Avoid unrelated lockfile changes.

## OpenSpec is part of every assigned task

- Start one spec-driven change per milestone in `openspec/changes/<change-id>/`. Include `proposal.md`, `design.md` and `tasks.md`. Link the GitHub issue, parent migration task IDs and acceptance gate. Reuse the change when continuing work.
- Create a **separate `specs/<capability>/spec.md` for each numbered task** inside that change. Map each task ID to its spec in `tasks.md`. Describe observable behavior with SHALL requirements and WHEN/THEN scenarios for success and failure. Include the test command or manual procedure and expected result. Backfill missing specs for work already underway.
- Update OpenSpec **as work progresses**, not only at handoff. At each checkpoint record what passed, failed or remains blocked, with reproducible evidence in the change. Update only your assigned rows in the parent checklist. Keep unsupported claims unchecked. Commit specs alongside the behavior they describe.
- Keep proposals separate from implemented contracts in `openspec/specs/`. Reconcile the latter on integration. Refresh the repository map when adding or archiving a change. Do not duplicate unrelated milestones or overwrite another contributor's evidence.

## Pull requests and integration

- For the M0–M7 migration, workers may push their own scoped branches and open PRs without waiting for manual owner review. Reference the issue and include verification and remaining gaps. Use a draft for blocked integration.
- The coordinator handles merges in dependency order. Check the combined diff, resolve conflicts, run the checks below and require passing CI before merging. Do not bypass repository protections, self-approve reviews, or force-push shared history. Merge permission does not authorize a release or a claim of device compatibility.

## Before handoff

Run from the repository root with stable Rust. Stage new paths before checking the map.

```sh
cargo fmt --check
cargo build --locked --bin openplayd
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/check_agents.py
openspec validate --all --strict --no-interactive
```

**Update this file in the same change** if you add, remove, rename or reassign a component, change commands, or alter an invariant. Fix affected links and retain other contributors' rows when resolving conflicts. Do not add task logs or placeholder modules. The map check detects path drift, not stale descriptions. Review those manually.

For receiver lifecycle changes, also run `cargo test --locked --manifest-path tests/fixtures/m15/consumer/Cargo.toml --target-dir target/m15`. This independent package is outside the root test suite.

For local `--hls` output changes, also run `python3 scripts/check_hls.py` after the default build with FFmpeg and libx264 available. Keep the input operator-selected, flat, finite and clear. Do not resolve segment URLs or follow segment symlinks.

For native pairing changes, run `cargo test --locked --features discovery,pairing` and `cargo clippy --locked --features discovery,pairing --all-targets -- -D warnings`. For mirroring or standalone music changes, run both with `discovery,mirroring` as well. For direct playback changes, run both with `direct`, which needs `ffmpeg` with libx264 and crypto output. Reach local origins only through `Policy::allowing` in tests, and never log an address, URL or sender. Never print a PIN anywhere but the operator's terminal, and never format provider errors or outcomes.

For optional native output changes, run `cargo test --locked --features gstreamer --test gstreamer` and `cargo clippy --locked --features gstreamer --all-targets -- -D warnings` with the GStreamer SDK and base plugins. Supply trusted bounded sinks explicitly and use only in-memory appsinks in tests. Never select a device automatically.

Report the issue, files changed, commands run, actual outcomes and remaining blockers. Separate simulated, reference and hardware results. Mark tasks complete only with evidence. Do not close an issue when its required device checks are missing.
| `tests/native/` | Paired loopback music sender and timestamped memory sink tests included by `tests/native.rs` |
