# Receiver guide

[← openplayd](../README.md) · [What has been tested](#what-has-been-tested) · [Test procedures](../scripts/e2e/README.md)

Run commands from the repository root. The default build uses a local RTSP listener. Only enable discovery or native receiver modes on a trusted network. Use low speaker volume for the first test and keep pairing PINs out of logs.

- **Local inputs:** [Audio and video](#receive-a-local-stream) · [HLS playlist](#pipe-a-local-hls-playlist-to-a-player) · [YouTube relay](#run-the-youtube-end-to-end-relay-check)
- **Network setup:** [Discovery](#optional-discovery) · [Pairing](#try-native-pairing) · [Storage](#persistent-pairing) · [Metrics](#local-metrics)
- **Playback:** [Mirroring](#try-screen-mirroring) · [Music](#standalone-music) · [Direct video](#try-playing-videos-directly)
- **Output:** [Sound devices](#choose-where-sound-plays) · [Gain](#sender-volume) · [Sync](#routing-and-timing) · [Profiles and export](#profiles-and-optional-exports)
- **Platforms:** [Debian 13](#try-it-on-a-debian-13-tv-computer) · [GStreamer](#check-the-native-adapters)

## Receive a local stream

Start one receiver per stream. Only use a trusted local publisher: there is no password. Redirect binary stdout to a file or a decoder. The receiver exits after one connection by default. For L16 only, append `--sessions N` (1 to 1000) after the port to concatenate that many sequential sessions. Each session has its own timeline and buffers. A failed session stops the run. PAUSE or FLUSH discards pending media, and RECORD resumes a paused sender.

```sh
cargo run --locked -- \
  --receive l16 7000 > received.pcm
```

In another terminal, send two seconds of stereo audio:

```sh
ffmpeg -re -f lavfi \
  -i 'sine=frequency=523:duration=2' \
  -ac 2 -ar 44100 -c:a pcm_s16be \
  -f rtsp -rtsp_transport tcp \
  rtsp://127.0.0.1:7000/stream
```

The output is 44.1 kHz stereo signed 16-bit big-endian PCM. For video, use `--receive h264 7000 > received.h264` and send H.264 with in-band parameter sets. Output is Annex B. Only one track over interleaved TCP is accepted. To check both modes with generated inputs, run `cargo build --locked` then `python3 scripts/check_ingress.py` with FFmpeg and libx264 installed.

## Pipe a local HLS playlist to a player

For a trusted, owned clear recording in a local directory, run:

```sh
cargo run --quiet --locked -- --hls ./recording/index.m3u8 | ffplay -f mpegts -i -
```

This one-shot mode opens no listener and does not fetch URLs. It copies the listed MPEG-TS segments to binary stdout without decoding. Use a finite FFmpeg-style version 3 media playlist with `ENDLIST` and simple sibling filenames. The limits are 64 KiB per playlist, 512 entries and 1 MiB per segment. Master playlists, live updates, protected content, unsupported tags, paths and symlink entries are rejected. A later error can leave an already-written prefix. See the [profile](../openspec/changes/implement-m6-hls/design.md#local-output-73) and [decode check](../openspec/changes/implement-m6-hls/evidence.md#local-output-73).

## Local metrics

To check the receiver from the same computer, start the local probe with metrics enabled:

```sh
cargo run --locked -- --metrics 127.0.0.1:9797 --port 0
```

In a second terminal, run `curl -fsS http://127.0.0.1:9797/metrics`. To monitor playback instead, put `--metrics 127.0.0.1:9797` **before** `--mirror`, `--direct` or `--music` in the examples below. The option also works before `--native` and the advertised OPTIONS probe. You can use `[::1]:9797` instead, or choose port `0` and read the assigned address from stderr.

For Prometheus on the same machine, add a job under `scrape_configs`:

```yaml
scrape_configs:
  - job_name: openplayd
    static_configs:
      - targets: ['127.0.0.1:9797']
```

- `openplayd_active_connections` counts open control connections. `openplayd_rejections_total` counts capacity refusals, not incorrect PINs. Look at `openplayd_pairing_total{outcome="failure"}` for unsuccessful or abandoned pairing attempts.
- `openplayd_active_media_sessions`, `openplayd_media_starts_total` and `openplayd_media_ends_total` distinguish `mirror`, `direct` and `music`. A direct clip resumed after reaching its end starts a new active interval.
- `rate(openplayd_video_frames_submitted_total[1m])` estimates frames per second sent to output, **not** confirmed monitor refresh. Compare it with `openplayd_video_frames_dropped_total`. `openplayd_audio_output_samples_total` counts individual PCM channel samples, two per stereo sample frame.

HTTP is off unless requested. The endpoint is local and unauthenticated: other users of the computer can read these totals. openplayd does not push metrics anywhere, save history, or include PINs, addresses, device names, media titles or URLs. Stopping the receiver closes the endpoint. A new process starts at zero.

For Rust applications, keep a clone of `openplayd::telemetry::Metrics::default()` and pass it to `receiver.with_metrics(metrics.clone())` before `start()`. Call `metrics.snapshot()` for typed counters or `metrics.prometheus()` for text. To serve HTTP separately, retain the guard returned by `openplayd::telemetry::http::Exporter::bind(addr, metrics)` until shutdown.

## Optional discovery

To check whether another computer can find openplayd on a trusted LAN, replace `192.168.1.42` with the receiver’s LAN address:

```sh
cargo run --locked \
  --features discovery -- \
  --advertise --bind 192.168.1.42:7000
```

This advertises the RTSP `OPTIONS` probe, **not** a media receiver. Press **Ctrl+C** to withdraw it. A [Debian peer found the macOS probe](../openspec/changes/implement-m2-discovery/evidence.md#two-host-retry-december-29-2026-utc) and confirmed shutdown twice.

## Name your receiver

Choose what appears in the AirPlay picker with `--name`. For example, on a trusted LAN:

```sh
cargo run --release --locked --features direct -- \
  --mirror --name "Lounge TV" --bind 192.168.1.42:7000 --direct --sound
```

Replace the address with your own. Put `--name NAME` immediately after `--native`, `--mirror`, `--direct` or `--music` (after `--persistent` if used). The default is `openplayd`. Quote names with spaces. Use 1–63 UTF-8 bytes without surrounding whitespace, control characters or a leading hyphen. Choose a unique name: a reported discovery conflict stops startup. The Rust equivalent is `receiver.with_name("Lounge TV")?` on a `native::Receiver`. Renaming doesn't reset saved pairings.

## Try native pairing

Use `--native` only to test pairing. It refuses all media requests. To see a desktop, [try screen mirroring](#try-screen-mirroring) instead. You don't need to run `--native` first.

On a trusted network, replace `192.168.1.42` with the receiver's LAN address and run:

```sh
cargo run --release --locked \
  --features discovery,pairing -- \
  --native --bind 192.168.1.42:7000
```

Keep the terminal open for the PIN. Startup fails if you redirect stdout. On macOS, the terminal app needs Local Network access to announce the receiver. By default, each connection needs a new PIN.

To show the terminal only while a PIN is needed, watch stderr for `openplayd: pairing: PIN shown` and `openplayd: pairing: ended`. Count overlapping prompts, hiding the terminal at zero. Clear the count on process exit or EOF. A repeat display in the same prompt doesn't increment the count. The end marker means the prompt closed, not that pairing succeeded. Never capture or log terminal stdout. Rust callers can subscribe with `with_pin_events`.

A device may not list a receiver that offers no media. Only simulated senders have paired in this mode. [The Mac we tried](../COMPATIBILITY.md#temporary-probe-with-a-real-mac) needed a four-digit PIN and features that `--native` doesn't advertise.

## Persistent pairing

To keep pairings across restarts, put `--persistent` immediately after `--native`, `--mirror`, `--direct` or `--music`, before `--bind`. Use `--list-pairings` to see local handles and `--forget-pairing HANDLE` to revoke one.

The private `pairings.json` registry lives in `~/Library/Application Support/openplayd` on macOS or `$XDG_STATE_HOME/openplayd` (default `~/.local/state/openplayd`) on Linux. Private keys stay separate in Keychain or a provisioned systemd credential. Check the [storage requirements](../openspec/changes/add-receiver-parity/trust.md) first. If storage is unavailable, startup fails. Real key stores and Apple device reconnects remain unverified.

## Try screen mirroring

For video only, install FFmpeg with `ffplay` and replace `192.168.1.42` with the receiver's address on your trusted network:

```sh
cargo run --release --locked \
  --features discovery,mirroring \
  -- --mirror \
  --bind 192.168.1.42:7000
```

Choose **openplayd** under **Screen Mirroring** and enter the four-digit PIN from the terminal. Only one screen can be shown at a time. Close the `ffplay` window to end the session or press **Ctrl+C** in the terminal to stop the receiver.

- **Sound:** The receiver refuses requests for sound unless you specify `--sound` or `--null-sound`. Add `--sound` as in the [quick start](../README.md#try-screen-mirroring) for the default speakers or [choose another output](#choose-where-sound-plays). If the sender includes sound, openplayd waits up to half a second for the matching picture. It doesn't correct for delay in the players or speakers.
- **If pairing fails:** Check that you're using `--mirror`, not `--native`. Mirroring advertises buffered audio because [the Mac we tested](#what-has-been-tested) required it for pairing, but it can't play buffered audio.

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

## Standalone music

Use `--music` for real-time Apple Lossless (ALAC) audio without a video window. It accepts 44.1 kHz, 16-bit stereo with 352 samples per channel, not buffered audio or URLs. [Only a simulated sender has been tested](#what-has-been-tested).

Install FFmpeg with `ffplay`. On a trusted network, replace `192.168.1.42` with the receiver's LAN address and run this in a terminal for the pairing PIN:

```sh
cargo run --release --locked \
  --features discovery,mirroring \
  -- --music \
  --bind 192.168.1.42:7000 --sound
```

Keep `--sound` for the default output or add an [exact device name](#choose-where-sound-plays) after it. The receiver checks the output before announcing itself on the network.

Add `--music-sync 40` after sound selection to delay the local music timeline by 40 ms. The range is -999 to 999 ms. This is not evidence of synchronization with a sender clock. Include the `artwork` feature and append `--artwork` to display track metadata and covers in a Unix terminal. Neither recording nor a display is required for audio.

For a silent test without advertising or a device, use `cargo test --locked --features discovery,mirroring --lib --test native music::`. The [Rust example](../tests/native/music.rs) sends the audio to memory with `Receiver::with_music`.

## Profiles and optional exports

`openplayd --check-video --mirror-video 1280x720:24 --direct-video 1280x720:30` checks requests without binding or opening devices. In a media mode, pass only the applicable profile after the address. A valid request does not verify hardware support or measured frame rate.

To inspect a high-refresh preference without starting a receiver:

```sh
cargo run --locked -- --check-video \
  --mirror-video 1280x720@144:24 \
  --direct-video 1920x1080@240:30
```

Here `@144` requests a display refresh rate in Hz and `:24` requests a video frame rate in fps. The built-in player has no display probe. For these two requests it prints `selected=60Hz confirmed=unknown fallback=true`. It neither changes the monitor mode nor measures the display. A library host can supply real display modes to `Request::resolve_display` and report an observed rate separately. See [display readback](../openspec/changes/configure-media-output/tasks.md#134-display-refresh-readback-6-21).

On Unix, mirror and standalone music can optionally [record or forward owned clear media](../openspec/changes/export-receiver-media/usage.md). Pairing alone does not grant permission to save anything. Exports are off by default, require explicit choices, and are not supported for direct playback.

## Try playing videos directly

With `--direct`, the sender supplies a video URL and openplayd fetches and plays the video. [Only a simulated sender has been tested](#what-has-been-tested). A Mac or iPhone might not list the receiver or start playback.

Install `ffmpeg` and `ffplay`. On a trusted network, replace `192.168.1.42` with the receiver's LAN address and run:

```sh
cargo run --release --locked \
  --features direct -- --direct \
  --bind 192.168.1.42:7000 --sound
```

Enter the four-digit PIN from the terminal on the sending device. By default, openplayd remembers paired senders until it stops. Omit `--sound` for video only, or [choose the output](#choose-where-sound-plays). To allow mirroring as well, use `--mirror --bind 192.168.1.42:7000 --direct --sound` after the `--`.

- **What plays by default:** clear, complete videos over HTTP or HTTPS, as one file (such as MP4) or as HLS. The default output is 1280x720 at 30 pictures per second.
- **What is refused:** DRM or live videos, speeds other than normal, and addresses on your own network or this computer.
- **Who controls it:** the sender that started the video. Others are refused until it ends or stops unless `--takeover` is enabled.
- **When the source fails:** the receiver retries. If the source sends nothing or almost nothing and no new picture can be shown for 12 seconds, it closes the window and tells the sender that playback failed, instead of leaving a frozen picture. On a slow connection that keeps sending, it buffers for up to 60 seconds before it gives up. The terminal says why, without naming the video.

Press **Ctrl+C** to stop, then start your previous receiver. This example never saves pairings to disk or records video.

### Encrypted HLS

If your provider supplies an authorized AES-128 HLS stream, add `--hls-aes128` to direct mode:

```sh
cargo run --release --locked --features direct -- \
  --direct --bind 192.168.1.42:7000 --sound --hls-aes128
```

Use a complete playlist with whole MPEG-TS (`.ts`) segments and identity keys. The media playlist, encrypted segments and key must use HTTPS. The key must come from the same origin as the media playlist. Encrypted segments and keys cannot redirect. Key rotation and signed key URLs work without copying cookies or passwords. If access expires, start the video again with a fresh URL.

This does not support DRM, SAMPLE-AES, encrypted byte ranges or encrypted fragmented MP4. The local `--hls` command still accepts only clear recordings.

In Rust, pass `openplayd::direct::Hls::default().with_aes128()` to `Receiver::with_direct_hls` on the native receiver. Keep the host’s maximum log level at Info or lower throughout playback: verbose HTTP logs can expose signed addresses, so this option refuses to load videos at Debug or Trace.

## Try it on a Debian 13 TV computer

**Untested on a real TV computer.** CI runs this build in a Debian 13 container with a simulated screen and sound output. No Mac or iPhone has connected to openplayd on Linux. Picture and sound on a TV, delay, dropped frames, long runs, PipeWire and Wi-Fi are untested.

You need an x86_64 computer with a Wayland desktop that is already running, and `ffplay` (`sudo apt install ffmpeg`). Use a trusted LAN.

1. **Copy.** Open a passing [Rust workflow run](https://github.com/zexianchoo/openplayd/actions/workflows/test.yml) on `main`. Replace `123456789` with the run ID from its URL and `user@tv` with your desktop login and host. Run these commands on your own computer with the GitHub CLI. Artifacts expire after 30 days.

   ```sh
   bundle=openplayd-debian13-x86_64
   gh run download 123456789 \
     -R zexianchoo/openplayd \
     -n "$bundle"
   scp "$bundle.tar.gz" user@tv:
   ```

2. **Check.** Log in as the desktop user. The check starts no receiver and leaves UxPlay alone. It opens the sound output for a moment of silence and does not change the volume.

   ```sh
   ssh -t user@tv
   bundle=openplayd-debian13-x86_64
   tar xzf "$bundle.tar.gz"
   cd "$bundle"
   ./try_mirror.sh check
   ```

3. **Start.** If UxPlay is running, stop it first with `systemctl --user stop uxplay.service`, substituting your service name. The script refuses to start beside it. Run the command below, choose **openplayd** under **Screen Mirroring** and enter the PIN from this terminal. The bundled player requests full screen.

   ```sh
   ./try_mirror.sh start
   ```

4. **Stop.** Press Ctrl+C in that terminal.
5. **Go back to UxPlay.** Run this from your own computer. It also works if openplayd crashed or the connection dropped, because it first stops any openplayd and players left running. It does not change whether UxPlay starts at boot.

   ```sh
   bundle=openplayd-debian13-x86_64
   ssh user@tv \
     "$bundle/try_mirror.sh" back
   ```

The TV needs no keyboard. Everything is in that one folder, and nothing starts by itself. To remove it, delete the folder and the archive.

If the check picks the wrong network, port or sound output, set them: `ADDRESS=<ip> PORT=<port> OUTPUT="<name>" ./try_mirror.sh check`, and the same before `start`.

## What has been tested

These results describe individual setups. They don’t certify every device or operating system.

- **[Screen mirroring](../COMPATIBILITY.md#--mirror-with-a-real-mac):** An iPhone paired with a macOS 27.3 receiver and the user confirmed the phone screen appeared on the Mac. This QA run used `--mirror --null-sound` (silent) on December 29, 2026 UTC. A separate Mac test showed the desktop and a moving pattern for 33 seconds. Neither run measured delay, frame rate or reconnect behavior.
- **[Mirrored sound](../openspec/changes/implement-m9-mirroring/tasks.md#--mirror---sound-with-a-real-mac-december-25-2026):** A test build decoded a tone sent by the same Mac. Output went to a silent test device, not speakers. Only a simulated sender was used to check audio and video timing.
- **[Video by URL](../openspec/changes/implement-direct-airplay-playback/tasks.md#evidence):** A simulated sender played generated videos from a local test server. No Apple device or YouTube app was used. The [browser relay](#run-the-youtube-end-to-end-relay-check) is a separate test.
- **[Standalone music](../openspec/changes/add-receiver-parity/music.md#paired-route-and-cli):** A simulated sender streamed ALAC. The decoded stereo samples matched the expected audio in memory. No physical sender or speakers were used.
- **[Discovery](#optional-discovery):** On one IPv4 LAN, a Debian 13 computer found the macOS probe, received an `OPTIONS` reply and saw the service disappear after shutdown. Both runs passed. This checked discovery and withdrawal, not pairing or playback.

See the [compatibility report](../COMPATIBILITY.md) for the full results, including [local FFmpeg and HLS checks](../COMPATIBILITY.md#integrated-local-checks-december-21-2026).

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
