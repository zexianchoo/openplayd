# ![openplayd · AirPlay receiver in Rust](docs/assets/openplayd.svg)

<p align="center">
  <a href="https://github.com/zexianchoo/openplayd/actions/workflows/test.yml"><img alt="Rust CI on main" src="https://github.com/zexianchoo/openplayd/actions/workflows/test.yml/badge.svg?branch=main"></a>
  <a href="Cargo.toml"><img alt="Rust edition 2024" src="https://img.shields.io/badge/Rust-2024-f5af72?style=flat-square"></a>
  <a href="LICENSE"><img alt="GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-58d7bc?style=flat-square"></a>
</p>

<p align="center">
  <a href="#try-it"><strong>Quick start</strong></a> ·
  <a href="#receiver-modes">Receiver modes</a> ·
  <a href="#rust-library">Rust library</a> ·
  <a href="docs/receiver-guide.md">CLI guide</a> ·
  <a href="COMPATIBILITY.md">Compatibility</a>
</p>

**openplayd** is an independent Rust rewrite of [UxPlay](https://github.com/FDH2/UxPlay). Run the receiver from a terminal or embed it in a Rust program. The same library powers both paths.

> [!IMPORTANT]
> Native AirPlay is experimental. One Mac paired and mirrored its own desktop for 33 seconds. Direct video and standalone music have only been tested with simulated senders. There’s no verified iPhone setup yet. [What we measured →](COMPATIBILITY.md)

## Try it

With stable Rust and Git installed, start a local RTSP server. No FFmpeg, Apple device or LAN advertisement is needed.

```sh
git clone https://github.com/zexianchoo/openplayd.git
cd openplayd
cargo run --locked
```

In a second terminal, send an `OPTIONS` request with Python 3:

```python
import socket

with socket.create_connection(("127.0.0.1", 7000), timeout=3) as s:
    s.sendall(b"OPTIONS * RTSP/1.0\r\nCSeq: 1\r\n\r\n")
    s.shutdown(socket.SHUT_WR)
    print(s.makefile("r").read())
```

```text
RTSP/1.0 200 OK
CSeq: 1
Public: OPTIONS
Content-Length: 0
```

This checks the listener, not media playback. Stop it with **Ctrl+C**. If port 7000 is busy, use `cargo run --locked -- --port 0` and put the printed port in the probe.

**Want moving pictures instead?** [Send local H.264 or stereo PCM](docs/receiver-guide.md#receive-a-local-stream) with FFmpeg, or [pipe a local HLS recording to a player](docs/receiver-guide.md#pipe-a-local-hls-playlist-to-a-player).

## Receiver modes

![Mirrored screen, video URL or ALAC stream → paired openplayd session → video frames or PCM audio](docs/assets/routes.svg)

| Mode | Input | Output |
| :--- | :--- | :--- |
| [`--mirror`](docs/receiver-guide.md#try-screen-mirroring) | Screen capture | H.264 video in an `ffplay` window. Add `--sound` for mirrored audio. |
| [`--direct`](docs/receiver-guide.md#try-playing-videos-directly) | Media URL | Plays a complete file or HLS video. No watch pages, live streams, DRM or private network URLs. |
| [`--music`](docs/receiver-guide.md#standalone-music) | Real-time ALAC | 44.1 kHz stereo audio without a video window. Optional terminal artwork on Unix. |

### Try screen mirroring

Install FFmpeg with `ffplay`. On a trusted LAN, replace `192.168.1.42` with the receiver’s own LAN address and run this in an interactive terminal:

```sh
cargo run --release --locked --features discovery,mirroring -- \
  --mirror --bind 192.168.1.42:7000 --sound
```

Choose **openplayd** in Screen Mirroring and enter the PIN shown in the terminal. Stop with **Ctrl+C**. Pairings are temporary by default. See [persistent pairing](docs/receiver-guide.md#try-native-pairing) for key storage and revocation.

- **Audio:** [Choose an output](docs/receiver-guide.md#choose-where-sound-plays), [limit sender volume](docs/receiver-guide.md#sender-volume) or [adjust timing](docs/receiver-guide.md#routing-and-timing).
- **Display:** [Inspect a 144 or 240 Hz request](docs/receiver-guide.md#profiles-and-optional-exports). The CLI does not switch monitor modes. Display Hz and video fps are independent.
- **Linux:** [Try the Debian 13 bundle](docs/receiver-guide.md#try-it-on-a-debian-13-tv-computer), including the checks and steps to return to UxPlay.

## Rust library

Use a local path dependency, for example `openplayd = { path = "../openplayd" }` for a sibling checkout. This example asks the OS for an available loopback port, starts the probe and shuts it down without installing a process-wide signal handler.

```rust
use openplayd::receiver::{Error, Receiver};

fn main() -> Result<(), Error> {
    let receiver = Receiver::loopback(([127, 0, 0, 1], 0).into())?;
    let mut running = receiver.start()?;
    println!("Listening on {}", running.local_addr());
    running.shutdown()
}
```

For a complete program that waits for input or receives a stream, see the [standalone Rust consumer](tests/fixtures/m15/consumer/src/main.rs). It imports only the [public API](src/receiver.rs).

## Test and contribute

```sh
cargo test --locked
```

CI builds and tests on Linux, macOS and Windows. The [offline playback checks](scripts/e2e/README.md) send generated media to both the CLI and the library consumer. They check decoded output and deliberately insert silence, repeated frames and missing frames to verify that the tests catch them.

| If you want to… | Start here |
| --- | --- |
| Compare behavior with UxPlay | [Feature map](openspec/changes/migrate-uxplay-to-rust/parity.md) · [Reference and license inventory](openspec/changes/migrate-uxplay-to-rust/reference.md) |
| Test a real sender | [Device test plan](openspec/changes/qualify-receiver-e2e/runbook.md) · [Compatibility report](COMPATIBILITY.md) |
| Understand the code | [Source map](openspec/changes/migrate-uxplay-to-rust/design.md) · [RTSP contract](openspec/specs/rtsp-control/spec.md) · [Milestones](openspec/changes/migrate-uxplay-to-rust/tasks.md) |
| Report a problem or send a patch | [Issues](https://github.com/zexianchoo/openplayd/issues) · [Contributing](CONTRIBUTING.md) · [Maintaining](MAINTAINING.md) |

## Credits and license

[GPL-3.0-only](LICENSE). Credit for the original receiver goes to [antimof](https://github.com/antimof/UxPlay), [FDH2](https://github.com/FDH2/UxPlay) and the [UxPlay contributors and predecessor projects](https://github.com/FDH2/UxPlay#uxplay-authors). This is an independent rewrite, not an official UxPlay release.

The code in `src/auth/fairplay/` is adapted from `rust-airplay`, which translated UxPlay’s `fairplay_playfair.c` into Rust. Its [notice](src/auth/fairplay/NOTICE.md) gives the source, authors and licenses. It is compiled only with the `mirroring` feature. UxPlay’s PlayFair library is not included.
