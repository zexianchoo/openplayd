## Context

[Issue #21](https://github.com/zexianchoo/openplayd/issues/21) follows [M5 #6](https://github.com/zexianchoo/openplayd/issues/6) and depends on [M8 #20](https://github.com/zexianchoo/openplayd/issues/20). The [parent design](../migrate-uxplay-to-rust/design.md) places authorization before media ownership. Existing paired headless output is a useful test boundary, not native negotiation or physical output evidence.

## Goals / Non-Goals

Carry supported clear screen content and sound through one authorized session. Preserve format ordering, synchronization and bounded shutdown. Do not implement pairing, new cryptography of our own, protected playback, a fallback relay, automatic device selection or an always-on LAN service.

## Decisions

### 10.1 Admit the route before allocating output

Require explicit operator opt-in, a selected interface, display and audio endpoint, a reviewed M8 provider and a supported media path before exposing the route. Check endpoint availability without opening a renderer. Treat an OS Screen Mirroring request as distinct from a direct media URL, local RTP publication or HLS control. Bind negotiation to the M8 grant for that connection. Validate the requested route, formats, dimensions and resource limits before starting either sink. If startup partially succeeds, stop the first sink and fail the operation. Never substitute a default device or return a success for unsupported media.

Keep native transport parsing outside renderers. Use the [paired output boundary](../implement-m5-video/design.md) for clear samples only. A session owner maps both streams onto one monotonic timeline, tags work with the current generation and serializes output commands. Bound incomplete frames, queues and sink submissions by bytes and count. A format change invalidates incompatible pending work. Announce the new format and resume video at a supported sync frame. Reject late completions. A slow sink must not block cancellation.

On stop, grant expiry, disconnect, timeout or sink failure, reject new work, cancel reads and pending writes, discard both queues, stop both sinks, join workers and release session resources once. A reconnect creates a fresh owner and requires its own M8 decision. Do not reuse a grant, clock anchor or queued sample from the old connection.

### FairPlay setup and mirror keys

The owner approved FairPlay code for M9 on 2026-12-25. It was excluded before. The reason is evidence from macOS (`AirPlay/1015.8.1`): after pairing, the Mac rejected a receiver that offered no authentication type. It accepted FairPlay (bit 14), or MFi and token methods that appear to need Apple-issued credentials.

With FairPlay answered, the same Mac started mirroring to the temporary probe on 2026-12-25. Two parts are separate:

1. **`/fp-setup` replies.** Two fixed-format answers: one of four constant messages, then an echo of the last 20 request bytes. The Mac required FairPlay to be advertised and used this exchange.
2. **PlayFair key unwrap.** Needed only when a sender puts a wrapped `ekey` in its session `SETUP`, as UxPlay handles. This Mac sent none. Its video opened with a key derived from the pairing secret (HKDF-SHA512, salt `DataStream-Salt<streamConnectionID>`, ChaCha20-Poly1305 per frame, header as associated data).

So part 1 and the pairing-derived key came first. Both are merged in [PR #30](https://github.com/zexianchoo/openplayd/pull/30) behind the `mirroring` build feature, and `--mirror` uses them. Part 2 is not in `main`. Add it only if a tested sender, such as an iPhone, sends `ekey`.

Limits on the exception:

- Use it only to answer `/fp-setup` and, if needed, unwrap the `ekey` of a screen-mirroring session, on a connection that already holds an M8 grant.
- Copy an existing GPL-compatible translation and keep its notices. Do not write our own. Record the source, revision, licenses and a comparison with UxPlay's C.
- Compile and advertise it only in the opt-in native mirroring mode. The default probe and the pairing-only build do not contain it.
- Never log the handshake, the wrapped key or the unwrapped key. Tests use synthetic values, not device captures.
- It does not extend to protected (DRM) video, which stays out of scope.

UxPlay's README calls the legal status of the underlying PlayFair library unclear. Anyone distributing a build with it takes on that uncertainty.

### Mirrored sound

The request fields and packet layout come from open-source senders and receivers. One Mac has since sent sound that this receiver decoded ([evidence](tasks.md#--mirror---sound-with-a-real-mac-december-25-2026)).

- **Key.** The Mac's request had no `shk`. Its sound opened with the key that video uses, derived from the pairing secret and that stream's `streamConnectionID`. A sender that does send `shk`, as doubletake does, is still read that way. If a sender stops a keyless stream and starts it again with the same ID on the same connection, the key repeats, so recorded packets from the first stream would be accepted. They must come from the sender's address, and a new ID or connection prevents it.
- **Decoder.** `rusty_aac` is pinned to 2.3.1 without its `simd` feature, because it parses network input. In review, its 480-sample AAC-ELD path had no `unsafe` code. About 35 million damaged packets caused no panic and no output of the wrong size with overflow checks on. Panics are still contained and output size is still checked. Repeat the review before changing the version.
- **Output.** A second `ffplay` plays the sound. `--sound` alone uses the system's default audio output, and `--sound DEVICE` selects one by its exact name. `ffplay` has no option for this, so the name goes to SDL, which it plays through, in `SDL_AUDIO_DEVICE_NAME`. `--sound` alone removes that variable, or a value set in the shell would replace the default. With SDL 2.32.10, a name that matches nothing fails and does not fall back to the default.
- **Output check.** Before listening, the receiver plays 22 ms of silence and looks for `audio open failed` in what `ffplay` reports, because it exits with 0 either way. For a named output, it first checks that a name no device has is refused with that message. Otherwise an `ffplay` whose SDL ignores the variable would play on the default output unnoticed. A crash, a timeout after 10 seconds or 64 KiB of errors fails the check. If a later FFmpeg changes that message, a named output is refused and a missing default output is noticed only when sound starts.
- **Timing against the picture.** Video is shown as it arrives, and sound waits for it (`src/mirror/sync.rs`). Each video frame header has a sender time, and sync packets on the sound control port give the sender time of a sound sample. The quickest recent frame shows how long the picture takes, and sound is held for the same time. The timing exchange is not needed, because both times come from the sender's clock.
  - Field meanings follow UxPlay's `raop_rtp.c`, `raop_rtp_mirror.c` and `raop_ntp.c`. It notes that this format's sound is sent 7497 samples (170 ms) before it is due, and that sound and video times can count from different years, 1900 and 1970. Both are accepted.
  - A wait over 500 ms is not believable, so that sound plays at once, as it does before the first picture or sync packet. Once sound has waited, frames that are 50 ms to 5 s overdue are dropped, or later sound would stay behind. This happens after a network stall. If overdue frames recur for more than a second with gaps of at most 200 ms, sound plays anyway. This tolerates jitter around the 50 ms threshold without counting a long stall as continuous lateness. An early frame starts a new wait.
  - If picture times go back by more than 500 ms, the sender's clock restarted or the last time was wrong, and the known delay is forgotten. A delay that rises for good, or a smaller step back, is followed within 20 s, and sound is early until then.
  - Sync packets are not encrypted. A forged one, which must appear to come from the sender's address, can shift sound by up to 500 ms or remove it for a time.
  - The two `ffplay` processes hold media for about the same time, so nothing corrects for it. [Measured](tasks.md#difference-between-the-players-december-25-2026), sound left its player 2 to 7 ms after the matching picture. Delay in the display and the speakers is not measured or corrected.

**Feature bits.** `--sound` adds bit 9 (audio, `SupportsAirPlayAudio` in the provider crate) and bit 21 (AAC-ELD at 44.1 kHz in stereo, by doubletake's naming). The tested Mac asked for sound with both, and sent only video with either one alone. Bits 18, 19 and 20 (PCM, ALAC and AAC-LC) are not needed and would overclaim, because the receiver refuses those formats.

Do not try bit 41 (PTP) or 59 (`streamConnections`): they promise session layouts that are not built.

### 10.2 Measure the output the user sees and hears

Use the [manual T9 procedure](specs/mirror-device/spec.md) on a trusted LAN. An owned flash-and-tone fixture provides known marker IDs. Observe the selected display and speaker on one calibrated measurement timebase. Record physical offsets and misses separately from sink scheduling. Label the sender, route and exact backend for every result. Keep only sanitized measurements, not screen recordings, credentials or private captures.

### 10.3 Prepare a Debian trial

- **Build in Debian 13.** The hosted runner uses a newer glibc, so a binary built directly on it might not start on Debian 13. The Linux job builds in a `rust:1-trixie` container instead.
- **Terminal.** The script runs in an SSH terminal. The PIN appears there and not on the TV, so the machine needs no terminal program.
- **UxPlay.** The script looks for the process and for a user service with `airplay` or `uxplay` in its name, because a restarting service briefly has no process. It only refuses. Stopping UxPlay stays with the operator. `back` starts it again, after stopping any openplayd left from a dropped SSH connection, which the TV computer may not notice for a long time. Starting UxPlay later, while openplayd runs, is not prevented.
- **Full screen.** The folder has its own `ffplay`, first on `PATH`, that adds `-fs` for the video player and then becomes the real one with `exec`. The receiver itself is unchanged.
- **Memory.** The script prints the available memory and refuses to start below 400 MB. In the CI container, playing 1920x1080 video full screen peaked at 237 MB and sound at 52 MB. Adding 32 MB for the video queue gives 321 MB, and the rest is margin. Drawing on a real GPU may need a different amount.
- **Rebuild.** CI does not run when only the base branch moves. Merge the base into the PR branch and push to get a new artifact. `SOURCE` in the folder names the commit.
- **Wayland.** SDL 2 prefers X11 when both exist, so the script selects Wayland.

The artifact contains the FairPlay setup code described above. It is a short-lived CI artifact, not a release.

## Risks / Trade-offs

Native negotiation may require a mode the receiver cannot support. Record the first blocked step instead of weakening authorization or substituting a local publisher. A sender application may switch from screen mirroring to direct media playback. End the mirror observation at that switch and classify the new route independently. Missing instruments or a missing sender leave the corresponding T9 case unverified.

## Migration Plan

Implement the rest of [10.1](tasks.md) behind an explicit opt-in with offline clear fixtures first. Qualify 10.2 manually under the [parent T9 gate](../migrate-uxplay-to-rust/testing.md) before making a device claim. To roll back, disable the route, withdraw its capability, drain active sessions and verify the default loopback probe.

The device trials so far are runs of a temporary probe outside `main` and one short `--mirror` run. Their [results](tasks.md#evidence) guide this design but do not count as T9.
