# [wip] openplayd

**openplayd is an independent, work-in-progress Rust rewrite of [UxPlay](https://github.com/FDH2/UxPlay)**, targeting macOS, Linux and Windows.

Credit for the original receiver goes to [antimof](https://github.com/antimof/UxPlay), [FDH2](https://github.com/FDH2/UxPlay) and [the UxPlay contributors and predecessor projects](https://github.com/FDH2/UxPlay#uxplay-authors). We're rebuilding the C/C++ receiver in Rust, not claiming the original work as ours. This is not an official UxPlay release.

**Not yet a working AirPlay receiver.** The prototype answers RTSP `OPTIONS` on `127.0.0.1:7000`. It does not advertise on the network, pair with devices, mirror screens, or play media.

## Try it

Use stable Rust with edition 2024 support. The default build needs no external crates or media libraries.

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

## Discovery tests (library only)

Run `cargo test --locked --features discovery` for the [M2 acceptance cases](openspec/changes/implement-m2-discovery/specs/discovery-acceptance/spec.md). These use synthetic addresses, a fake registrar and loopback TCP. Building with this feature does not start multicast or add CLI options to the binary.

The proposed `--advertise --bind <local-ip:port>` mode is **not wired into the daemon**. After integration, use it only on a trusted test LAN: anyone who can reach the selected address can send unauthenticated control requests. Omit both options and restart to return to loopback. DNS-SD visibility alone does not establish OPTIONS reachability, mirroring picker visibility or playback support. See [T2 evidence and outstanding checks](openspec/changes/implement-m2-discovery/evidence.md).

## Design and license

The binary owns connection admission. The library separates bounded TCP framing from RTSP parsing and responses. Discovery belongs to the listener, not individual client threads.

Licensed under [GPL-3.0-only](LICENSE). The current probe replaces openplayd's own Go implementation and does not include UxPlay source or its third-party media components.

## Specifications

- [Current RTSP contract](openspec/specs/rtsp-control/spec.md) and [proposed LAN discovery](openspec/changes/add-receiver-discovery/proposal.md)
- [C/C++ to Rust migration map](openspec/changes/migrate-uxplay-to-rust/design.md), [milestones](openspec/changes/migrate-uxplay-to-rust/tasks.md) and [testing plan](openspec/changes/migrate-uxplay-to-rust/testing.md)
- [Contributing](CONTRIBUTING.md) and [maintainer guide](MAINTAINING.md)
