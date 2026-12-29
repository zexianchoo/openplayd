# ![openplayd · AirPlay receiver in Rust](docs/assets/openplayd.svg)

<p align="center">
  <a href="https://github.com/zexianchoo/openplayd/actions/workflows/test.yml"><img alt="Rust CI on main" src="https://github.com/zexianchoo/openplayd/actions/workflows/test.yml/badge.svg?branch=main"></a>
  <a href="Cargo.toml"><img alt="Rust edition 2024" src="https://img.shields.io/badge/Rust-2024-f5af72?style=flat-square"></a>
  <a href="LICENSE"><img alt="GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-58d7bc?style=flat-square"></a>
</p>

<p align="center">
  <a href="#quick-start"><strong>Quick start</strong></a> ·
  <a href="#check-the-local-listener">Local check</a> ·
  <a href="#receiver-modes">Receiver modes</a> ·
  <a href="#rust-library">Rust library</a> ·
  <a href="docs/receiver-guide.md">Receiver guide</a>
</p>

**openplayd** turns your computer into an AirPlay receiver. Mirror a screen in a window, play a video by URL, or listen to lossless audio without opening a video player.

Run it from a terminal or [embed it in a Rust app](#rust-library). It’s an independent Rust rewrite of [UxPlay](https://github.com/FDH2/UxPlay).

> [!NOTE]
> **openplayd is under active development and is not yet stable.** Command-line options and Rust APIs may change between releases.

## Quick start

With Git and stable Rust installed, get the source:

```sh
git clone https://github.com/zexianchoo/openplayd.git
cd openplayd
```

### Try screen mirroring

Install FFmpeg with `ffplay`. On macOS, allow Local Network access for your terminal app. Use a trusted network and replace `192.168.1.42` with the LAN address of the computer running openplayd.

Start with the volume low, or omit `--sound` for video only:

```sh
cargo run --release --locked \
  --features discovery,mirroring \
  -- --mirror \
  --bind 192.168.1.42:7000 --sound
```

1. On your iPhone or Mac, open **Control Center → Screen Mirroring**.
2. Select **openplayd** and enter the four-digit PIN from the terminal. Your screen appears in an `ffplay` window.
3. Press **Ctrl+C** in the terminal to stop.

[Check device compatibility](docs/receiver-guide.md#what-has-been-tested) before setting up a dedicated receiver.

<a name="try-it"></a>

### Check the local listener

No Apple device or FFmpeg needed. With no options, openplayd listens only on `127.0.0.1:7000` and answers RTSP `OPTIONS` requests. It doesn't advertise on your network or play media.

```sh
cargo run --locked
```

In a second terminal, start Python 3, paste this code and press Enter on a blank line:

```python
import socket

addr = ("127.0.0.1", 7000)
request = b"OPTIONS * RTSP/1.0\r\n"
request += b"CSeq: 1\r\n\r\n"
with socket.create_connection(
    addr, timeout=3
) as s:
    s.sendall(request)
    s.shutdown(socket.SHUT_WR)
    print(s.makefile("r").read())
```

You should see:

```text
RTSP/1.0 200 OK
CSeq: 1
Public: OPTIONS
Content-Length: 0
```

Stop the listener with **Ctrl+C**. If port 7000 is busy, run `cargo run --locked -- --port 0` and replace `7000` in the Python example with the printed port.

Want to try playback without an Apple device? [Stream from FFmpeg](docs/receiver-guide.md#receive-a-local-stream) or [play a local HLS recording](docs/receiver-guide.md#pipe-a-local-hls-playlist-to-a-player).

## Receiver modes

![Mirrored screen, video URL or ALAC stream → paired openplayd session → video frames or PCM audio](docs/assets/routes.svg)

- **Show a screen** with [`--mirror`](docs/receiver-guide.md#try-screen-mirroring). Watch H.264 video in a window, with optional sound.
- **Play a video by URL** with [`--direct`](docs/receiver-guide.md#try-playing-videos-directly). Use a complete file or HLS video (including [opt-in AES-128](docs/receiver-guide.md#encrypted-hls)), not a watch page, live stream, DRM video or private network URL.
- **Listen without video** with [`--music`](docs/receiver-guide.md#standalone-music). Stream real-time ALAC in 44.1 kHz stereo and optionally show cover art in a Unix terminal.

Pairings are temporary by default. To keep them across restarts, [set up persistent pairing](docs/receiver-guide.md#persistent-pairing).

[Choose speakers](docs/receiver-guide.md#choose-where-sound-plays) · [Limit volume](docs/receiver-guide.md#sender-volume) · [Adjust sync](docs/receiver-guide.md#routing-and-timing) · [Check video settings](docs/receiver-guide.md#profiles-and-optional-exports) · [Try the Debian 13 TV bundle](docs/receiver-guide.md#try-it-on-a-debian-13-tv-computer)

## Rust library

If the two projects are side by side, add `openplayd = { path = "../openplayd" }` under `[dependencies]` in your app’s `Cargo.toml`. This starts the local listener on a free port, prints its address and shuts it down:

```rust
use openplayd::receiver::{
    Error, Receiver,
};

fn main() -> Result<(), Error> {
    let addr = ([127, 0, 0, 1], 0);
    let receiver =
        Receiver::loopback(addr.into())?;
    let mut server = receiver.start()?;
    println!("{}", server.local_addr());
    server.shutdown()
}
```

See the [example app](tests/fixtures/m15/consumer/src/main.rs) for how to wait for input or receive a stream using the [public API](src/receiver.rs).

## Test and contribute

```sh
cargo test --locked
```

[Report a problem](https://github.com/zexianchoo/openplayd/issues) · [Contribute](CONTRIBUTING.md) · [Offline playback checks](scripts/e2e/README.md) · [Compatibility report](COMPATIBILITY.md) · [Compare with UxPlay](openspec/changes/migrate-uxplay-to-rust/parity.md)

## Credits and license

[GPL-3.0-only](LICENSE). Credit for the original receiver goes to [antimof](https://github.com/antimof/UxPlay), [FDH2](https://github.com/FDH2/UxPlay) and the [UxPlay contributors and predecessor projects](https://github.com/FDH2/UxPlay#uxplay-authors). This is an independent rewrite, not an official UxPlay release.

The code in `src/auth/fairplay/` is adapted from `rust-airplay`, which translated UxPlay’s `fairplay_playfair.c` into Rust. Its [notice](src/auth/fairplay/NOTICE.md) gives the source, authors and licenses. It is compiled only with the `mirroring` feature. UxPlay’s PlayFair library is not included.
