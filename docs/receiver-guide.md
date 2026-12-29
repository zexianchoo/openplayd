# Receiver guide

[← openplayd](../README.md) · [Compatibility](../COMPATIBILITY.md) · [Test procedures](../scripts/e2e/README.md)

Run commands from the repository root. The default build uses a local RTSP listener. Only enable discovery or native receiver modes on a trusted network. Use low speaker volume for the first test and keep pairing PINs out of logs.

| Local inputs | Paired inputs | Output and testing |
| --- | --- | --- |
| [Audio and video](#receive-a-local-stream) | [Pairing and storage](#try-native-pairing) | [Sound devices](#choose-where-sound-plays) |
| [HLS playlist](#pipe-a-local-hls-playlist-to-a-player) | [Mirroring](#try-screen-mirroring) | [Gain](#sender-volume) · [Sync](#routing-and-timing) |
| [Discovery](#optional-discovery) | [Music](#standalone-music) | [Profiles and export](#profiles-and-optional-exports) |
| [YouTube relay](#run-the-youtube-end-to-end-relay-check) | [Direct video](#try-playing-videos-directly) | [Debian 13](#try-it-on-a-debian-13-tv-computer) · [GStreamer](#check-the-native-adapters) |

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

## Pipe a local HLS playlist to a player

For a trusted, owned clear recording in a local directory, run:

```sh
cargo run --quiet --locked -- --hls ./recording/index.m3u8 | ffplay -f mpegts -i -
```

This one-shot mode opens no listener and does not fetch URLs. It copies the listed MPEG-TS segments to binary stdout without decoding. Use a finite FFmpeg-style version 3 media playlist with `ENDLIST` and simple sibling filenames. The limits are 64 KiB per playlist, 512 entries and 1 MiB per segment. Master playlists, live updates, protected content, unsupported tags, paths and symlink entries are rejected. A later error can leave an already-written prefix. See the [profile](../openspec/changes/implement-m6-hls/design.md#local-output-73) and [decode check](../openspec/changes/implement-m6-hls/evidence.md#local-output-73).

## Optional discovery

Only on a trusted LAN, use `cargo run --locked --features discovery -- --advertise --bind <local-ip>:7000` with a specific local interface address. This advertises the OPTIONS probe, **not** the media receiver. Stop with Ctrl+C to withdraw the record. A [Debian peer found the macOS probe](../openspec/changes/implement-m2-discovery/evidence.md#two-host-retry-december-29-2026-utc) and confirmed shutdown twice.

## Try native pairing

Experimental. This mode has not been shown to pair with a real iPhone or Mac. The one Mac we tested is not expected to pair with it, because that Mac needed a four-digit PIN and [features](../COMPATIBILITY.md#temporary-probe-with-a-real-mac) that only `--mirror` offers. To pair a Mac, [try screen mirroring](#try-screen-mirroring) instead.

On a trusted LAN, run `cargo run --release --locked --features discovery,pairing -- --native --bind <local-ip>:7000` in a terminal. It advertises an AirPlay receiver that can only pair. The PIN appears in that terminal, and startup fails if stdout is redirected. On macOS the app running it needs Local Network access, otherwise startup reports that it cannot announce. After pairing there is nothing to play: every media request is refused. By default this mode saves nothing and each connection needs a new PIN. An iPhone or Mac may not list a receiver that offers no media.

**Optional persistent pairing:** put `--persistent` immediately after `--native`, `--mirror`, `--direct` or `--music`. The private `pairings.json` registry is in `~/Library/Application Support/openplayd` on macOS, or `$XDG_STATE_HOME/openplayd` (default `~/.local/state/openplayd`) on Linux. Private keys stay separate in Keychain or a provisioned systemd credential. Read [storage requirements and limitations](../openspec/changes/add-receiver-parity/trust.md) first. Unavailable storage fails closed. `--list-pairings` shows local handles and `--forget-pairing HANDLE` revokes one. No real key store or Apple reconnect is qualified yet.

## Try screen mirroring

Experimental. It has worked in short runs with one Mac, and has not been tried with an iPhone. Install an FFmpeg build with `ffplay`. On a trusted LAN, run `cargo run --release --locked --features discovery,mirroring -- --mirror --bind <local-ip>:7000` in a terminal. Type the four-digit PIN from that terminal on the sender. The screen should open in an `ffplay` window, one at a time. Closing the window ends the session.

Add `--sound` at the end to also play sound, if the sender asks for it, on the system's default audio output. Without `--sound` or `--null-sound`, a request for sound is refused. One Mac has sent sound to a test build with the same settings, and no iPhone has been tried. Sound waits for the matching picture, up to half a second. This was only tested with a simulated sender, and delay inside the players and speakers is not corrected.

### Routing and timing

For a mirror or direct session, omit sound options for video alone. Use `--null-sound` instead of `--sound [DEVICE]` to consume PCM without opening an audio device. Add `--null-video` to consume pictures without opening a window, keeping normal picture timing. With sound enabled, `--no-video` instead suppresses the display, asks for at most one mirrored frame per second and removes the mirror picture wait. Neither option skips direct video decoding. Fully headless output does not need ffplay. Direct still needs ffmpeg.

After sound selection, `--latency 0.5` reports 500000 microseconds in `/info` without changing deadlines (0 to 10 seconds, default 0.25). Mirrored audio alone accepts `--mirror-sync yes` (default), `no` or a signed millisecond offset from -999 to 999. Positive values delay sound. For example `--sound --mirror-sync -20` moves the audio deadline 20 ms earlier where a matching picture clock exists. No device timing results are claimed.

### Sender volume

With sound enabled on a mirror, standalone music or direct session, the paired owner can change PCM gain without affecting the host mixer. Put `--volume 0.5 --ceiling-db -12` after `--sound` and any device name to start halfway along the slider and limit the output to -12 dB. The defaults are full position (1) and a 0 dB ceiling. The bottom position and explicit mute keep the stream running with zero samples. Use `--gain-db LOW[:HIGH]` to change the default `-30:0` range and `--taper` to raise intermediate levels. The ceiling is applied last. At half position, readback is -15 dB flat or -10 dB tapered before limiting. These controls have no Apple device evidence.

### Choose where sound plays

Put the output's exact name after `--sound`, in quotes, for example `--sound "MacBook Air Speakers"`. At startup, openplayd plays a moment of silence to check that the output opens. If the name does not match, it stops instead of using another output. Names that start with `-` are refused.

To list the names:

- **macOS:** `system_profiler SPAudioDataType`. Use the name of a device that has output channels.
- **Windows (PowerShell):** `Get-PnpDevice -Class AudioEndpoint -Status OK | Select-Object FriendlyName`. Names look like `Speakers (Realtek(R) Audio)`.
- **Linux with PulseAudio or PipeWire:** `pactl list sinks | grep Description`.

Choosing an output has been tried with real devices on one Mac, using silence. The Windows and Linux names have not been tried, and names with accents or other non-English letters might not match on Windows. Unplugging the output during a session has not been tested.

This mode always advertises buffered audio, which it cannot play, because the one Mac we tested would not pair without it. It advertises mirrored sound only with `--sound` or `--null-sound`. The [M9 tasks](../openspec/changes/implement-m9-mirroring/tasks.md) list what is left.

## Standalone music

The experimental `--music` route accepts pushed realtime ALAC (44.1 kHz, 16-bit stereo, 352 samples per channel) from a paired sender. It does not start video, fetch a URL or accept buffered audio. No iPhone or Mac has tried this route.

Build with `--features discovery,mirroring`. The CLI syntax is `openplayd --music --bind IP:PORT --sound [DEVICE]`. It requires a trusted LAN, an operator terminal for the pairing PIN and `ffplay`. The required `--sound` selects the default output or an [exact device name](#choose-where-sound-plays). The output check runs before advertisement. For a silent test without advertising or a device, use `cargo test --locked --features discovery,mirroring --lib --test native music::`. The [Rust consumer](../tests/native/music.rs) supplies a memory sink to `Receiver::with_music`.

Add `--music-sync 40` after sound selection to delay the local music timeline by 40 ms. The range is -999 to 999 ms. This is not evidence of synchronization with a sender clock. Include the `artwork` feature and append `--artwork` to display track metadata and covers in a Unix terminal. Neither recording nor a display is required for audio.

## Profiles and optional exports

`openplayd --check-video --mirror-video 1280x720:24 --direct-video 1280x720:30` checks requests without binding or opening devices. In a media mode, pass only the applicable profile after the address. A valid request does not verify hardware support or measured frame rate.

To inspect a high-refresh preference without starting a receiver:

```sh
cargo run --locked -- --check-video --mirror-video 1280x720@144:24 --direct-video 1920x1080@240:30
```

Here `@144` requests a display refresh rate in Hz and `:24` requests a video frame rate in fps. The built-in player has no display probe. For these two requests it prints `selected=60Hz confirmed=unknown fallback=true`. It neither changes the monitor mode nor measures the display. A library host can supply real display modes to `Request::resolve_display` and report an observed rate separately. See [display readback](../openspec/changes/configure-media-output/tasks.md#134-display-refresh-readback-6-21).

On Unix, mirror and standalone music can optionally [record or forward owned clear media](../openspec/changes/export-receiver-media/usage.md). Pairing alone does not grant permission to save anything. Exports are off by default, require explicit choices, and are not supported for direct playback.

## Try playing videos directly

**No Apple device has tried this.** It was tested on one computer with a simulated sender, generated videos and a local web server. An iPhone or Mac might not list the receiver or might refuse to play to it.

Here the sender gives the receiver a video's address, and the receiver fetches and plays it. Install both `ffmpeg` and `ffplay`. On a trusted LAN, run this in a terminal:

```sh
cargo run --release --locked --features direct -- --direct --bind <local-ip>:7000 --sound
```

Leave out `--sound` for silent videos, or [choose the output](#choose-where-sound-plays). To allow mirroring as well, use `--mirror --bind <local-ip>:7000 --direct --sound`. Type the four-digit PIN from the terminal on the sender. By default the receiver remembers paired senders until it stops.

- **What plays:** clear, complete videos over HTTP or HTTPS, as one file (such as MP4) or as HLS. The default output is 1280x720 at 30 pictures per second.
- **What is refused:** protected or live videos, speeds other than normal, and addresses on your own network or this computer.
- **Who controls it:** the sender that started the video. Others are refused until it ends or stops unless `--takeover` is enabled.
- **When the source fails:** the receiver retries. If the source sends nothing or almost nothing and no new picture can be shown for 12 seconds, it closes the window and tells the sender that playback failed, instead of leaving a frozen picture. On a slow connection that keeps sending, it buffers for up to 60 seconds before it gives up. The terminal says why, without naming the video.

To go back, stop it with Ctrl+C and start your previous receiver. The example does not save pairings or record video. The [task list](../openspec/changes/implement-direct-airplay-playback/tasks.md) has the test results and what is left.

## Try it on a Debian 13 TV computer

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

## Check the native adapters

With GStreamer development libraries and the app and video conversion plugins installed, run `cargo test --locked --all-features --test gstreamer --test av`. The library accepts caller-provided sinks for signed 16-bit **little-endian** PCM and RGBA. This is separate from the **big-endian** L16 wire stream. There is no automatic output-device selection. Use `cargo test --locked --all-features --test av realtime_native_soak -- --ignored --nocapture` for the 30-minute headless timing test plus 10 seconds of warm-up. It is excluded from normal tests and hosted CI.

## Run the YouTube end-to-end relay check

This optional check needs Google Chrome, Python 3 with Playwright, and FFmpeg with WebM, Opus and libx264 support. It contacts YouTube only when invoked. Run in a disposable Python environment:

```sh
cargo build --locked --bin openplayd
python3 -m venv .venv
.venv/bin/python -m pip install playwright==1.66.1
.venv/bin/python -B scripts/check_youtube.py
```

On Windows use `.venv\Scripts\python.exe`. The test plays [Big Buck Bunny](https://www.youtube.com/watch?v=aqz-KE-bpKQ) in a fresh headless browser, pauses, seeks, resumes and checks a few seconds in memory. It compares audio samples and decoded moving video frames after **separate** local RTSP sends. No login, user profile, camera, microphone or desktop capture is needed. Do not sign in or disable restrictions if playback is unavailable. It is excluded from CI. A passing relay is **not** a passing [native YouTube AirPlay test](../openspec/changes/qualify-youtube-playback/specs/youtube-device/spec.md).
