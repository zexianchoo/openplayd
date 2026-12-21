# [wip] openplayd

An experimental AirPlay receiver written in Rust for macOS, Linux, and Windows.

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

## Design and license

The binary owns connection admission. The library separates bounded TCP framing from RTSP parsing and responses. Future discovery, session management and media playback should remain independent of the parser.

Licensed under [GPL-3.0-only](LICENSE). Inspired by [UxPlay](https://github.com/FDH2/UxPlay). This prototype replaces openplayd's own Go implementation and does not include UxPlay source or its third-party media components.

## Specifications

See the [implemented RTSP contract](openspec/specs/rtsp-control/spec.md) and [proposed LAN discovery](openspec/changes/add-receiver-discovery/proposal.md). Run `openspec validate --all --strict` to validate both.
