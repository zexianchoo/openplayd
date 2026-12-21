# [wip] openplayd

**openplayd is an independent, work-in-progress Rust rewrite of [UxPlay](https://github.com/FDH2/UxPlay)**, targeting macOS, Linux and Windows.

Credit for the original receiver goes to [antimof](https://github.com/antimof/UxPlay), [FDH2](https://github.com/FDH2/UxPlay) and [the UxPlay contributors and predecessor projects](https://github.com/FDH2/UxPlay#uxplay-authors). We're rebuilding the C/C++ receiver in Rust, not claiming the original work as ours. This is not an official UxPlay release.

**Not yet a working AirPlay receiver.** The prototype answers RTSP `OPTIONS` on `127.0.0.1:7000`. It does not advertise on the network, pair with devices, mirror screens, or play media.

## Try it

Use stable Rust with edition 2024 support. No external crates or media libraries are required.

```sh
cargo test --locked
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

If port 7000 is busy, use `cargo run --locked -- --port 0` and substitute the port printed on stderr in the probe. `--port` takes one to five decimal digits (0–65535). Zero asks the OS for a free port. Only the port can change, not the loopback address. Invalid arguments and bind failures exit nonzero without echoing input.

## Design and license

The binary parses configuration once, selects the OPTIONS probe and admits at most 32 concurrent connections. Diagnostics report the listener address or fixed event descriptions, not request data. The library separates bounded TCP framing from RTSP parsing and responses. Future discovery, session management and media playback should remain independent of the parser.

Licensed under [GPL-3.0-only](LICENSE). The current probe replaces openplayd's own Go implementation and does not include UxPlay source or its third-party media components.

## Specifications

- [Current RTSP contract](openspec/specs/rtsp-control/spec.md) and [proposed LAN discovery](openspec/changes/add-receiver-discovery/proposal.md)
- [C/C++ to Rust migration map](openspec/changes/migrate-uxplay-to-rust/design.md), [milestones](openspec/changes/migrate-uxplay-to-rust/tasks.md) and [testing plan](openspec/changes/migrate-uxplay-to-rust/testing.md)
- [M0 reference defaults and file license ledger](openspec/changes/migrate-uxplay-to-rust/reference.md)
- [Contributing](CONTRIBUTING.md) and [maintainer guide](MAINTAINING.md)
