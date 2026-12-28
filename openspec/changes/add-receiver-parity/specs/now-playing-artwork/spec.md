## ADDED Requirements

### Requirement: Opt-in local now-playing display

With operator opt-in the receiver SHALL display the authenticated owner's track metadata and inline JPEG or PNG cover. The library SHALL deliver bounded track updates to the configured sink only. It SHALL NOT log content, persist it by default or fetch remote media.

#### Scenario: Current track arrives

- **WHEN** the owner supplies title, artist, album and valid cover bytes for the current track with display enabled
- **THEN** the configured sink receives the current cover and matching plain text without interrupting audio

#### Scenario: Switch from music to video

- **WHEN** a standalone music session gives way to direct YouTube video or screen mirroring
- **THEN** the receiver clears the previous album art, metadata and reference without fetching thumbnails, and video is not covered by the music display

#### Scenario: Disclosure denied

- **WHEN** no artwork sink is enabled or a sender lacks authorization
- **THEN** no track data is published and audio delivery for the authorized owner continues

### Requirement: Bounded and current artwork

The receiver SHALL limit each text field to 4 KiB of UTF-8, each image to 4 MiB encoded and 4096 pixels per side, and decoded RGBA to 32 MiB. It SHALL keep at most one decode in flight and one pending replacement per session. It SHALL check session, track generation and update order before accepting input and again before publishing results.

#### Scenario: Invalid or late update

- **WHEN** input is malformed, oversized, unsupported, from another sender or a superseded decode completes late
- **THEN** the receiver discards the update without replacing current content or disrupting playback

#### Scenario: Track or ownership changes

- **WHEN** a new track starts, the owner clears state, playback stops, authorization expires, the session disconnects or display is disabled
- **THEN** the sink clears the previous text and image immediately and pending work cannot restore them, even if the next track lacks artwork

#### T10 verification

**Offline:** Use a loopback owner, memory sink and fake decoder. Send synthetic JPEG and PNG covers, delay one decode across a track change, test each bound exactly and one over, inject oversized images and URL references, then disconnect. Expect only current-owner updates to the selected sink, bounded rejection, no fetches and empty state after teardown.

**Physical:** On an isolated LAN, separately play owned local tracks with distinct embedded covers and one without from iPhone and Mac. Skip rapidly and stop. Check correct text and cover, no carryover and a blank display after stop. Record sender OS and distinguish missing sender updates from display failures.

#### Offline implementation evidence (11.3, 2026-12-28)

Specification-only, macOS arm64, Rust 1.100.1, branch parity/art from c120b0d. No UxPlay comparison or device run. See [11.3](../../tasks.md) for the integration gate.

- Run `cargo test --locked --features artwork --lib now_playing` with one build job. Initially failed to compile without Metadata and Cover. Three parser tests then passed. The independent [synthetic cases](../../../../../src/output/now_playing/tests.rs) generate PNGs and neutral JPEG blocks in memory. Expected and observed: correct RGBA, accepted 4096-byte text, 64 KiB DMAP item, 4 MiB JPEG, 4096-pixel sides and 32 MiB output, rejected over-limit sizes, truncated fields/images, duplicate fields, invalid UTF-8, controls, bad checksums, media mismatches and URL bodies.
- The optional `artwork` feature adds png 0.18.1 and zune-jpeg 0.5.15 with zune-core 0.5.3 (no JPEG SIMD). Reviewed the locked package manifests: these and the new transitive dependencies offer MIT except zlib-rs (Zlib). No copied reference code or third-party assets. Decode only static images, require a matching MIME and stream signature, ignore text and ICC chunks, bound JPEG scans to 32, check geometry before allocating pixels, expand channels in place. The 32 MiB ceiling is per RGBA buffer, not total process memory.
- Parser revision `0e06d2d`. The same test command initially lacked `NowPlaying` and `Sink`, then passed both [session regressions](../../../../../src/output/now_playing/lifecycle.rs). Separate registry allocations with the same numeric key, a synthetic policy, memory sink and a gated decoder exercise foreign owners, CSeq replay, malformed inputs, RTP timestamp wrap, supersession, FLUSH and drop. With the decoder held across a track change and six image requests, only the last current cover reached the sink. Reset cleared the display before decoder release and discarded the waiting replacement.
- The public library host creates one `NowPlaying` with the verified `SessionId`, exclusive grant deadline and a nonblocking `Sink` only when selected. Forward authorized music `SET_PARAMETER` with the actual connection ID, content type, raw `RTP-Info`, increasing CSeq and bytes. A valid DMAP `mlit` starts a generation. An empty DMAP body clears the track. JPEG, PNG and empty `image/none` must match its `rtptime`. Missing timestamps permit text only. A queued update does not promise successful decode. Never fail the audio stream for a rejected artwork update. Reset on flush and drop on grant loss, stop, route change or disable before handing the sink to another session.
- Session revision `51e0487`. Two further headless regressions move the exclusive grant deadline during decode and drop the session while the codec is held. Both passed with the five earlier tests. The held result and pending replacement were discarded, clear preceded worker join and the expired session rejected new input.
- Run `cargo test --offline --locked -j1 --features artwork --test now_playing`. The [public Rust consumer](../../../../../tests/now_playing.rs) passed: a synthetic authorized session received DMAP and an RGBA PNG over ephemeral loopback TCP. Text, alpha pixels and original encoded bytes matched. Simulated registry expiry cleared the memory sink once and released the session output. Only bodies traverse loopback in this test, not native RTSP, pairing or ALAC.
- The opt-in `Terminal::open()` adapter requires an exclusive Unix controlling terminal with ANSI truecolor. It opens no redirected output and uses a separate nonblocking descriptor. Display uses at most 16 by 8 terminal cells and 32 characters per field. The sink receives full accepted fields and decoded cover. Terminal I/O and clear on a failed device are best effort, not hardware-qualified.
- At `d4e026c`, `cargo test --offline --locked -j1 --features artwork --lib --test now_playing now_playing` passed the eight library tests, including the in-memory ANSI renderer. The filter excludes the separately run public consumer above. The renderer produced color only from RGBA, omitted encoded data, filtered injected controls and erased the prior image on text-only replacement. No terminal was opened. `cargo clippy --offline --locked -j1 --all-targets --features artwork -- -D warnings`, changed-file rustfmt, the repository map and strict OpenSpec validation passed. The shared host gate deferred the default full-suite run to integration.
- Standalone music dispatch and CLI `--artwork` selection depend on the 11.2 integration patch. Bind the verified owner and grant deadline from music output open. Wrap only write requests for the four supported MIME types and pass other requests through. When both presentation and private export are selected, share one decoder and deliver to both through a single sink. No sender compatibility or complete T10 claim. No registration, output, export or network request by default.
