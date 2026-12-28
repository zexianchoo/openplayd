# [wip] openplayd

**openplayd is an independent, work-in-progress Rust rewrite of [UxPlay](https://github.com/FDH2/UxPlay)**, targeting macOS, Linux and Windows.

Credit for the original receiver goes to [antimof](https://github.com/antimof/UxPlay), [FDH2](https://github.com/FDH2/UxPlay) and [the UxPlay contributors and predecessor projects](https://github.com/FDH2/UxPlay#uxplay-authors). We're rebuilding the C/C++ receiver in Rust, not claiming the original work as ours. This is not an official UxPlay release.

The goal is full [UxPlay feature parity](openspec/changes/migrate-uxplay-to-rust/parity.md) through a reusable Rust library and a standalone CLI built on that library. The roadmap describes work still to do. The [end-to-end test plan](openspec/changes/qualify-receiver-e2e/runbook.md) separates checks you can run locally from upstream comparisons and real Apple device trials.

**Not yet an AirPlay replacement.** No iPhone or Mac is supported today.

## What works today

| Feature | State in this checkout |
| --- | --- |
| Local test server | Works. It answers RTSP `OPTIONS` on `127.0.0.1:7000`. |
| Audio or video from a local program | Works for one unencrypted stream at a time. |
| Local HLS recording to a player | Works for simple, unprotected recordings. |
| PIN pairing | Experimental and opt-in. One Mac has paired, using `--mirror`. The pairing-only mode, `--native`, has not paired with an Apple device. |
| Screen mirroring | Experimental and opt-in. One Mac has mirrored to it in short runs. No iPhone has. |
| Sound while mirroring | Experimental. Add `--sound`. A test build received one Mac's sound, but nobody has listened to it yet. It is timed to the picture, but only tested with a simulated sender. You can [choose the output](#choose-where-sound-plays). |
| Playing a video over AirPlay, without mirroring | Experimental and opt-in, with [`--direct`](#try-playing-videos-directly). Tested only with a simulated sender. No iPhone, Mac or YouTube app has tried it. Protected (DRM) and live videos are refused. |
| Standalone music without mirroring | Experimental [`--music`](#standalone-music). Realtime ALAC only. No Apple device evidence. |

**One real Mac has mirrored its screen.** On December 25, 2026, it paired with `--mirror` and showed its desktop, including a moving test pattern, for 33 seconds. The receiver ran on the same Mac. Delay was not measured. In a later run with a test build, the Mac also sent sound: a test tone arrived at the right pitch. It was checked by measurement, not by ear. Screen rotation, reconnecting, long runs and iPhone mirroring are untested. See the [compatibility report](COMPATIBILITY.md#--mirror-with-a-real-mac) for details.

## Try it

Use current stable Rust. Cargo fetches the locked dependencies. The default build requires no native media libraries.

```sh
cargo test --locked
cargo run --locked -- --help
cargo run --locked
```

In a second terminal, run this Python 3 probe:

```python
import socket
with socket.create_connection(('127.0.0.1', 7000), timeout=3) as s:
    s.sendall(b'OPTIONS * RTSP/1.0\r\nCSeq: 1\r\n\r\n')
    s.shutdown(socket.SHUT_WR)
    print(s.makefile('r').read())
```

Expect `200 OK`, `CSeq: 1` and `Public: OPTIONS`. Stop the server with Ctrl+C.

If port 7000 is busy, use `cargo run --locked -- --port 0` and substitute the port printed on stderr in the probe. `--port` takes one to five decimal digits (0–65535). Zero asks the OS for a free port. This mode always uses loopback. Invalid arguments and bind failures exit nonzero without echoing input.

## Receive a local stream

Start one receiver per stream. Only use a trusted local publisher: there is no password. Redirect binary stdout to a file or a decoder. The receiver exits after one connection by default. For L16 only, append `--sessions N` (1 to 1000) after the port to concatenate that many sequential sessions. Each session has its own timeline and buffers. A failed session stops the run. PAUSE or FLUSH discards pending media, and RECORD resumes a paused sender.

```sh
cargo run --locked -- --receive l16 7000 > received.pcm
```

In another terminal, send two seconds of stereo audio:

```sh
ffmpeg -re -f lavfi -i 'sine=frequency=523:duration=2' -ac 2 -ar 44100 -c:a pcm_s16be -f rtsp -rtsp_transport tcp rtsp://127.0.0.1:7000/stream
```

The output is 44.1 kHz stereo signed 16-bit big-endian PCM. For video, use `--receive h264 7000 > received.h264` and send H.264 with in-band parameter sets. Output is Annex B. Only one track over interleaved TCP is accepted. To check both modes with generated inputs, run `cargo build --locked` then `python3 scripts/check_ingress.py` with FFmpeg and libx264 installed.

## Run the YouTube end-to-end relay check

This optional check needs Google Chrome, Python 3 with Playwright, and FFmpeg with WebM, Opus and libx264 support. It contacts YouTube only when invoked. Run in a disposable Python environment:

```sh
cargo build --locked --bin openplayd
python3 -m venv .venv
.venv/bin/python -m pip install playwright==1.66.1
.venv/bin/python -B scripts/check_youtube.py
```

On Windows use `.venv\Scripts\python.exe`. The test plays [Big Buck Bunny](https://www.youtube.com/watch?v=aqz-KE-bpKQ) in a fresh headless browser, pauses, seeks, resumes and checks a few seconds in memory. It compares audio samples and decoded moving video frames after **separate** local RTSP sends. No login, user profile, camera, microphone or desktop capture is needed. Do not sign in or disable restrictions if playback is unavailable. It is excluded from CI. A passing relay is **not** a passing [native YouTube AirPlay test](openspec/changes/qualify-youtube-playback/specs/youtube-device/spec.md).

## Pipe a local HLS playlist to a player

For a trusted, owned clear recording in a local directory, run:

```sh
cargo run --quiet --locked -- --hls ./recording/index.m3u8 | ffplay -f mpegts -i -
```

This one-shot mode opens no listener and does not fetch URLs. It copies the listed MPEG-TS segments to binary stdout without decoding. Use a finite FFmpeg-style version 3 media playlist with `ENDLIST` and simple sibling filenames. The limits are 64 KiB per playlist, 512 entries and 1 MiB per segment. Master playlists, live updates, protected content, unsupported tags, paths and symlink entries are rejected. A later error can leave an already-written prefix. See the [profile](openspec/changes/implement-m6-hls/design.md#local-output-73) and [decode check](openspec/changes/implement-m6-hls/evidence.md#local-output-73).

## Optional discovery

Only on a trusted LAN, use `cargo run --locked --features discovery -- --advertise --bind <local-ip>:7000` with a specific local interface address. This advertises the OPTIONS probe, **not** the media receiver. Stop with Ctrl+C to withdraw the record. Second-host discovery tests remain outstanding.

## Design and license

The probe admits up to 32 clients and joins workers on shutdown. Diagnostics use stderr. The library separates transport, session policy, paired audio/video scheduling, optional GStreamer output and HLS control. The paired renderer and HLS controller are not connected to an Apple device.

### Try native pairing

Experimental. This mode has not been shown to pair with a real iPhone or Mac. The one Mac we tested is not expected to pair with it, because that Mac needed a four-digit PIN and [features](COMPATIBILITY.md#temporary-probe-with-a-real-mac) that only `--mirror` offers. To pair a Mac, [try screen mirroring](#try-screen-mirroring) instead.

On a trusted LAN, run `cargo run --release --locked --features discovery,pairing -- --native --bind <local-ip>:7000` in a terminal. It advertises an AirPlay receiver that can only pair. The PIN appears in that terminal, and startup fails if stdout is redirected. On macOS the app running it needs Local Network access, otherwise startup reports that it cannot announce. After pairing there is nothing to play: every media request is refused. By default this mode saves nothing and each connection needs a new PIN. An iPhone or Mac may not list a receiver that offers no media.

**Optional persistent pairing:** put `--persistent` immediately after `--native`, `--mirror`, `--direct` or `--music`. The private `pairings.json` registry is in `~/Library/Application Support/openplayd` on macOS, or `$XDG_STATE_HOME/openplayd` (default `~/.local/state/openplayd`) on Linux. Private keys stay separate in Keychain or a provisioned systemd credential. Read [storage requirements and limitations](openspec/changes/add-receiver-parity/trust.md) first. Unavailable storage fails closed. `--list-pairings` shows local handles and `--forget-pairing HANDLE` revokes one. No real key store or Apple reconnect is qualified yet.

### Try screen mirroring

Experimental. It has worked in short runs with one Mac, and has not been tried with an iPhone. Install FFmpeg, which includes `ffplay`. On a trusted LAN, run `cargo run --release --locked --features discovery,mirroring -- --mirror --bind <local-ip>:7000` in a terminal. Type the four-digit PIN from that terminal on the sender. The screen should open in an `ffplay` window, one at a time. Closing the window ends the session.

Add `--sound` at the end to also play sound, if the sender asks for it, on the system's default audio output. Without `--sound` or `--null-sound`, a request for sound is refused. One Mac has sent sound to a test build with the same settings, and no iPhone has been tried. Sound waits for the matching picture, up to half a second. This was only tested with a simulated sender, and delay inside the players and speakers is not corrected.

#### Routing and timing

For a mirror or direct session, omit sound options for video alone. Use `--null-sound` instead of `--sound [DEVICE]` to consume PCM without opening an audio device. Add `--null-video` to consume pictures without opening a window, keeping normal picture timing. With sound enabled, `--no-video` instead suppresses the display, asks for at most one mirrored frame per second and removes the mirror picture wait. Neither option skips direct video decoding. Fully headless output does not need ffplay. Direct still needs ffmpeg.

After sound selection, `--latency 0.5` reports 500000 microseconds in `/info` without changing deadlines (0 to 10 seconds, default 0.25). Mirrored audio alone accepts `--mirror-sync yes` (default), `no` or a signed millisecond offset from -999 to 999. Positive values delay sound. For example `--sound --mirror-sync -20` moves the audio deadline 20 ms earlier where a matching picture clock exists. No device timing results are claimed.

#### Sender volume

With sound enabled on a mirror, standalone music or direct session, the paired owner can change PCM gain without affecting the host mixer. Put `--volume 0.5 --ceiling-db -12` after `--sound` and any device name to start halfway along the slider and limit the output to -12 dB. The defaults are full position (1) and a 0 dB ceiling. The bottom position and explicit mute keep the stream running with zero samples. Use `--gain-db LOW[:HIGH]` to change the default `-30:0` range and `--taper` to raise intermediate levels. The ceiling is applied last. At half position, readback is -15 dB flat or -10 dB tapered before limiting. These controls have no Apple device evidence.

#### Choose where sound plays

Put the output's exact name after `--sound`, in quotes, for example `--sound "MacBook Air Speakers"`. At startup, openplayd plays a moment of silence to check that the output opens. If the name does not match, it stops instead of using another output. Names that start with `-` are refused.

To list the names:

- **macOS:** `system_profiler SPAudioDataType`. Use the name of a device that has output channels.
- **Windows (PowerShell):** `Get-PnpDevice -Class AudioEndpoint -Status OK | Select-Object FriendlyName`. Names look like `Speakers (Realtek(R) Audio)`.
- **Linux with PulseAudio or PipeWire:** `pactl list sinks | grep Description`.

Choosing an output has been tried with real devices on one Mac, using silence. The Windows and Linux names have not been tried, and names with accents or other non-English letters might not match on Windows. Unplugging the output during a session has not been tested.

This mode always advertises buffered audio, which it cannot play, because the one Mac we tested would not pair without it. It advertises mirrored sound only with `--sound` or `--null-sound`. The [M9 tasks](openspec/changes/implement-m9-mirroring/tasks.md) list what is left.

### Standalone music

The experimental `--music` route accepts pushed realtime ALAC (44.1 kHz, 16-bit stereo, 352 samples per channel) from a paired sender. It does not start video, fetch a URL or accept buffered audio. No iPhone or Mac has tried this route.

Build with `--features discovery,mirroring`. The CLI syntax is `openplayd --music --bind IP:PORT --sound [DEVICE]`. It requires a trusted LAN, an operator terminal for the pairing PIN and `ffplay`. The required `--sound` selects the default output or an [exact device name](#choose-where-sound-plays). The output check runs before advertisement. For a silent test without advertising or a device, use `cargo test --locked --features discovery,mirroring --lib --test native music::`. The [Rust consumer](tests/native/music.rs) supplies a memory sink to `Receiver::with_music`.

Add `--music-sync 40` after sound selection to delay the local music timeline by 40 ms. The range is -999 to 999 ms. This is not evidence of synchronization with a sender clock. Include the `artwork` feature and append `--artwork` to display track metadata and covers in a Unix terminal. Neither recording nor a display is required for audio.

### Profiles and optional exports

`openplayd --check-video --mirror-video 1280x720:24 --direct-video 1280x720:30` checks requests without binding or opening devices. In a media mode, pass only the applicable profile after the address. A valid request does not verify hardware support or measured frame rate.

On Unix, mirror and standalone music can optionally [record or forward owned clear media](openspec/changes/export-receiver-media/usage.md). Pairing alone does not grant permission to save anything. Exports are off by default, require explicit choices, and are not supported for direct playback.

### Try playing videos directly

**No Apple device has tried this.** It was tested on one computer with a simulated sender, generated videos and a local web server. An iPhone or Mac might not list the receiver or might refuse to play to it.

Here the sender gives the receiver a video's address, and the receiver fetches and plays it. Install FFmpeg, which includes `ffmpeg` and `ffplay`. On a trusted LAN, run this in a terminal:

```sh
cargo run --release --locked --features direct -- --direct --bind <local-ip>:7000 --sound
```

Leave out `--sound` for silent videos, or [choose the output](#choose-where-sound-plays). To allow mirroring as well, use `--mirror --bind <local-ip>:7000 --direct --sound`. Type the four-digit PIN from the terminal on the sender. By default the receiver remembers paired senders until it stops.

- **What plays:** clear, complete videos over HTTP or HTTPS, as one file (such as MP4) or as HLS. The default output is 1280x720 at 30 pictures per second.
- **What is refused:** protected or live videos, speeds other than normal, and addresses on your own network or this computer.
- **Who controls it:** the sender that started the video. Others are refused until it ends or stops unless `--takeover` is enabled.
- **When the source fails:** the receiver retries. If the source sends nothing or almost nothing and no new picture can be shown for 12 seconds, it closes the window and tells the sender that playback failed, instead of leaving a frozen picture. On a slow connection that keeps sending, it buffers for up to 60 seconds before it gives up. The terminal says why, without naming the video.

To go back, stop it with Ctrl+C and start your previous receiver. The example does not save pairings or record video. The [task list](openspec/changes/implement-direct-airplay-playback/tasks.md) has the test results and what is left.

### Try it on a Debian 13 TV computer

**Untested on a real TV computer.** CI runs this build in a Debian 13 container with a simulated screen and sound output. No Mac or iPhone has connected to openplayd on Linux. Picture and sound on a TV, delay, dropped frames, long runs, PipeWire and Wi-Fi are untested.

You need an x86_64 computer with a Wayland desktop that is already running, and `ffplay` (`sudo apt install ffmpeg`). Use a trusted LAN.

1. **Copy.** Open the latest passing [Rust workflow run](https://github.com/zexianchoo/openplayd/actions/workflows/test.yml), note the number in its URL, and run this on your own computer. Artifacts expire after 30 days.

   ```sh
   gh run download <run-number> -R zexianchoo/openplayd -n openplayd-debian13-x86_64
   scp openplayd-debian13-x86_64.tar.gz <user>@<tv-computer>:
   ```

2. **Check.** Log in as the desktop user. The check starts no receiver and leaves UxPlay alone. It opens the sound output for a moment of silence and does not change the volume.

   ```sh
   ssh -t <user>@<tv-computer>
   tar xzf openplayd-debian13-x86_64.tar.gz && cd openplayd-debian13-x86_64
   ./try_mirror.sh check
   ```

3. **Start.** If UxPlay runs, stop its service yourself. The script refuses to start beside it. Then choose `openplayd` under Screen Mirroring on the sender and type the PIN from this terminal. The picture fills the TV.

   ```sh
   systemctl --user stop <uxplay-service>
   ./try_mirror.sh start
   ```

4. **Stop.** Press Ctrl+C in that terminal.
5. **Go back to UxPlay.** Run this from your own computer. It also works if openplayd crashed or the connection dropped, because it first stops any openplayd and players left running. It does not change whether UxPlay starts at boot.

   ```sh
   ssh <user>@<tv-computer> openplayd-debian13-x86_64/try_mirror.sh back
   ```

The TV needs no keyboard. Everything is in that one folder, and nothing starts by itself. To remove it, delete the folder and the archive.

If the check picks the wrong network, port or sound output, set them: `ADDRESS=<ip> PORT=<port> OUTPUT="<name>" ./try_mirror.sh check`, and the same before `start`.

### Check the native adapters

With GStreamer development libraries and the app and video conversion plugins installed, run `cargo test --locked --all-features --test gstreamer --test av`. The library accepts caller-provided sinks for signed 16-bit **little-endian** PCM and RGBA. This is separate from the **big-endian** L16 wire stream. There is no automatic output-device selection. Use `cargo test --locked --all-features --test av realtime_native_soak -- --ignored --nocapture` for the 30-minute headless timing test plus 10 seconds of warm-up. It is excluded from normal tests and hosted CI.

Licensed under [GPL-3.0-only](LICENSE). The default server replaces openplayd's own earlier Go version.

The code in `src/auth/fairplay/` is adapted from `rust-airplay`, which translated UxPlay's `fairplay_playfair.c` into Rust. Its [notice](src/auth/fairplay/NOTICE.md) gives the source, authors and licenses. It is compiled only with the `mirroring` feature. UxPlay's PlayFair library is not included.

## Specifications

- [Current RTSP contract](openspec/specs/rtsp-control/spec.md) and [opt-in LAN discovery](openspec/changes/add-receiver-discovery/proposal.md)
- [Native pairing](openspec/changes/implement-m8-pairing/tasks.md) and [screen mirroring](openspec/changes/implement-m9-mirroring/tasks.md) progress and evidence
- [C/C++ to Rust migration map](openspec/changes/migrate-uxplay-to-rust/design.md), [milestones](openspec/changes/migrate-uxplay-to-rust/tasks.md) and [testing plan](openspec/changes/migrate-uxplay-to-rust/testing.md)
- [M0 reference defaults and file license ledger](openspec/changes/migrate-uxplay-to-rust/reference.md)
- [Contributing](CONTRIBUTING.md) and [maintainer guide](MAINTAINING.md)
