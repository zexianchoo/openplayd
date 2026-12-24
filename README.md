# [wip] openplayd

**openplayd is an independent, work-in-progress Rust rewrite of [UxPlay](https://github.com/FDH2/UxPlay)**, targeting macOS, Linux and Windows.

Credit for the original receiver goes to [antimof](https://github.com/antimof/UxPlay), [FDH2](https://github.com/FDH2/UxPlay) and [the UxPlay contributors and predecessor projects](https://github.com/FDH2/UxPlay#uxplay-authors). We're rebuilding the C/C++ receiver in Rust, not claiming the original work as ours. This is not an official UxPlay release.

**Not yet an AirPlay replacement.** The default server answers RTSP `OPTIONS` on `127.0.0.1:7000`. A separate mode receives unencrypted audio or video from a local RTSP publisher. Experimental PIN pairing is opt-in and has not been tested with an Apple device. Screen mirroring and device playback are not implemented. See the [compatibility report](COMPATIBILITY.md).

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

The probe admits up to 32 clients and joins workers on shutdown. Diagnostics use stderr. The library separates transport, session policy, paired audio/video scheduling, optional GStreamer output and HLS control. The paired renderer and HLS controller are not connected to a live Apple sender.

### Try native pairing

Experimental and untested with a real iPhone or Mac. On a trusted LAN, run `cargo run --release --locked --features discovery,pairing -- --native --bind <local-ip>:7000` in a terminal. It advertises an AirPlay receiver that can only pair. The PIN appears in that terminal, and startup fails if stdout is redirected. On macOS the app running it needs Local Network access, otherwise startup reports that it cannot announce. After pairing there is nothing to play: every media request is refused. Pairings are never saved, so each connection needs a new PIN. A sender may not list a receiver that offers no media.

### Check the native adapters

With GStreamer development libraries and the app and video conversion plugins installed, run `cargo test --locked --all-features --test gstreamer --test av`. The library accepts caller-provided sinks for signed 16-bit **little-endian** PCM and RGBA. This is separate from the **big-endian** L16 wire stream. There is no automatic output-device selection. Use `cargo test --locked --all-features --test av realtime_native_soak -- --ignored --nocapture` for the 30-minute headless timing test plus 10 seconds of warm-up. It is excluded from normal tests and hosted CI.

Licensed under [GPL-3.0-only](LICENSE). The current probe replaces openplayd's own Go implementation and does not include UxPlay source or its third-party media components.

## Specifications

- [Current RTSP contract](openspec/specs/rtsp-control/spec.md) and [opt-in LAN discovery](openspec/changes/add-receiver-discovery/proposal.md)
- [C/C++ to Rust migration map](openspec/changes/migrate-uxplay-to-rust/design.md), [milestones](openspec/changes/migrate-uxplay-to-rust/tasks.md) and [testing plan](openspec/changes/migrate-uxplay-to-rust/testing.md)
- [M0 reference defaults and file license ledger](openspec/changes/migrate-uxplay-to-rust/reference.md)
- [Contributing](CONTRIBUTING.md) and [maintainer guide](MAINTAINING.md)
