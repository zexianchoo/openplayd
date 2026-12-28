# 11.2 standalone audio evidence

[Contract](specs/standalone-alac/spec.md) · [T10](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [issues #5 and #21](proposal.md#impact)

2026-12-28, macOS 27.3 arm64, Rust 1.100.1, base `c120b0d`. Offline implementation checks, synthetic inputs. No comparison with the pinned UxPlay, physical sender, sound device or LAN. No Apple compatibility finding.

## Decoder

The existing GPL-3.0-or-later `cidermill-airplay` 0.10.0 `receiver::PacketDecoder` uses `alac` 0.5.0 (MIT or Apache-2.0, default container features disabled). No additional dependency or adapted source. Reviewed the locked sources `src/receiver/audio.rs` and `src/dec.rs`: the provider sizes the decoder from the profile, checks predictor hazards, catches decode panics and returns interleaved i16 samples. The adapter fixes that profile, caps input at 2048 bytes, uses the existing thread-local diagnostic guard and rejects anything but 704 decoded samples. A failed decoder is discarded. This assumes Rust unwinding, not panic-abort.

The [213-byte FFmpeg 8.0 fixture](../../../tests/fixtures/music/README.md) is genuinely compressed, not encoded by the receiver provider. First failure: `rustc --edition=2024 --test src/music/mod.rs --emit=metadata` reported missing `Alac` (E0433) before implementation.

`cargo test --locked --features discovery,mirroring --lib music::` passed 1/1: exactly 1,408 bytes, truncated and oversized input rejected, subsequent ramp exact. Repository map passed. This slice tests decoding only.

## Paired route and CLI

Decoder revision `44d13b4`. With one offline Cargo job, `cargo test --offline --locked -j1 --features discovery,mirroring --lib --test native music::` passed 6 library and 4 external tests. `python3 scripts/check_agents.py` and `openspec validate --all --strict --no-interactive` passed. The host was under load, so no performance measurement is claimed.

- The external Rust consumer uses the provider's simulated sender over loopback TCP, encrypted control, peer-bound sealed UDP, and a memory sink. The native feature word includes audio and ALAC but not screen or buffered audio. There is no display dictionary. Neither a plaintext request nor buffered stream setup opens a sink. Validation failure prevents enabling the route.
- Realtime NTP setup and one type 96 stream use the existing bounded binary plist and sealed audio adapters. Require `ct=2`, `audioFormat=262144`, `sr=44100`, `spf=352`, 32-byte `shk`. No wrapped keys. Accept primary and resent datagrams, no retransmission requests. Sender clock probes do not drive playback. M4 anchors to the first accepted timestamp on the local audio clock. Reorder up to 32 packets or 64 KiB for 40 ms. Hold playout 60 ms, at most 64 additional encoded packets. Fail on saturation or sink error. Only nonblocking trusted sink implementations satisfy this contract.
- `65534,0,0,65535` gave `65534,65535,0` with zero loss and exact stereo bytes. A paused packet and an in-flight old timestamp did not play after FLUSH. `65534,0` after FLUSH declared one loss across wrap. The virtual clock also checked the late predecessor, deadline and queue limit. Teardown, disconnect, grant expiry and simulated blocked output closed the sink and released both UDP ports. Reconnect required fresh pairing. The session idle limit is 30 seconds.
- CLI `--music --bind IP:PORT --sound [DEVICE]` builds the same library route and validates `ffplay` before advertisement. A full player queue returns an error rather than silently dropping samples. FLUSH stops the child before acknowledging reset. Only CLI help, missing sink, contradictory mode and non-terminal refusal were exercised. No actual terminal pairing, player output, advertisement or device trial was run. No pre-existing mirror or direct functionality is required at runtime.

The combined receiver now claims the shared output lease after validation and before opening the sink. The ordered encoded tap precedes PCM gain. The local timeline accepts a signed music offset; a positive delay increases the bounded queue by at most 126 packets. The artwork and private file paths are optional and use a single metadata decoder.

## Verified preflight and resume

The 2026-12-28 loopback regression on `20d8fe2` returned 501 instead of 200 to the first encrypted `OPTIONS *` before SETUP. With the music dispatch fix, `cargo test --offline --locked -j1 --features discovery,mirroring --lib --test native music` passed 8 library and 5 external cases. The same paired socket continued through setup, pause, two pending compressed packets, RECORD and TEARDOWN. The memory sink received generation zero sequences 20 and 21 exactly once after resume. A second OPTIONS succeeded after both UDP ports were released.

## Sink integration boundary

Route revision `5a4aec8` plus the owner hook: `cargo test --offline --locked -j1 --features discovery,mirroring --lib --test native music` passed 8 library and 4 external tests. This includes the blocked sound queue with a silent stand-in child, each metadata body limit at the header boundary, and a 2 KiB synthetic parameter delivered with CSeq 75 and RTP time 352 over the paired connection. The display and volume implementations are separate lanes. No track contents are logged.

`Output.open` receives the registry's allocation identity and exact grant deadline. The getter and native deadline calculation match the shared playback implementation `5363918` to avoid estimating a later expiry after the reply. Delivery checks the deadline before the access-unit callback and again before PCM. `Sink::encoded` and `Sink::parameter` are optional and do nothing or refuse by default. Drop clears the session. No shared-lease or display composition result is claimed here.

## Combined route (pending combined validation)

The integration against f79cb80 uses one output gate across music, mirror and direct. The lease is requested after format validation and released after stream cleanup. A trailing --artwork on --music selects one session-local display when built with artwork. Optional display creation failure leaves music usable. Check hold, takeover, an in-memory display, duplicate CSeq rejection and reset via cargo test --offline --locked -j1 --features discovery,mirroring,artwork --lib --test native music. No real terminal is needed by these tests.
