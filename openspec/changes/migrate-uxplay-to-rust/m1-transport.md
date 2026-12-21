# M1 transport: issue #2

The [RTSP contract](../../specs/rtsp-control/spec.md) still allows **zero body bytes on every method**. `openplayd::serve(TcpStream)` remains the listener boundary. The transport applies one 15-second read budget per header, not per line or chunk. The framer limits consumption from a buffered reader so a complete header can end at byte 16,384 without consuming the next request. Dispatch borrows that frame only until the response is written. There is no HTTP dispatch, session state or background queue.

## T1 evidence, 2026-12-21

Rust revision `6766b80b16f09d7a87f266aab62a37e39b51b281`, macOS 27.3 arm64, stable rustc 1.100.1. Headless, no plugins or physical sender. All fixtures are original synthetic Rust literals or deterministic padding, GPL-3.0-only. No seed, captures or live services are needed. These are specification-only results, not a UxPlay baseline.

| Command / fixture | Expected and observed | Result |
|---|---|---|
| `cargo test --locked --lib transport::replay` / `probe_and_pipeline_are_segmentation_independent` | Whole input, every single split and byte-at-a-time returned identical complete replies. Two probes preserved `01` then `4294967295`. | Pass |
| Same / `eof_at_any_incomplete_prefix_is_silent` | Every incomplete prefix, including halfway, produced no reply. A preceding complete request retained its reply. | Pass |
| Same / `header_budget_includes_terminator_and_resets_per_request`, `budget_exhaustion_does_not_wait_for_another_chunk` | At chunk widths 1, 4095 and 4096, complete 16,383 and 16,384 byte headers succeeded followed by the next probe. A 16,385 byte header and 16,384 unterminated bytes stopped silently. Injected timeout distinguished a short frame from a full budget without waiting on a clock. | Pass |
| Same / `invalid_frame_is_terminal_even_with_a_buffered_probe`, `unsupported_methods_still_obey_framing` | Duplicate CSeq or length, overflow, transfer encoding, invalid length, broken request line and HTTP each returned one 400, never a trailing 200. Bodyless PLAY returned 501 and allowed the next probe. | Pass |
| `cargo test --locked --test control` / [loopback cases](../../../tests/control.rs) | Seven passed over ephemeral TCP. Before the fix a bare LF in the target produced two 200 replies. Now it yields one 400 and closure. | Pass |
| `cargo test --locked --lib wire::` / [checked reads](../../../src/wire.rs) | Network-order u16/u32 decoding and non-advancing short reads including `usize::MAX` passed. | Pass |

SHA-256 of the fixture source files at the tested revision (the [replay file](../../../src/transport/replay.rs) contains the chunk schedules and expected responses):

```text
aa6d807396bc7e35b00bafc17d11b339d079b62ddcae4e62bd33e1f3da68cf77  src/transport/replay.rs
40e1b3d29a1a4f7284c8bf0c01fbff60b3f3e94ff7169df26538c6937280869b  tests/control.rs
379b8d50841d26eb1998cbc7c1b5afc109f5a59a9da5494a6ba79b30780fa213  src/wire.rs
```

## Source review, not differential replay

Reviewed the [pinned UxPlay tree](https://github.com/FDH2/UxPlay/tree/df67c212a433cf6dda3676dd40c097900d24e645/lib) on 2026-12-21. The following files carry LGPL-2.1-or-later notices. These are behavioral comparisons only. No upstream implementation, generated parser, bindings or new dependencies were incorporated.

| Reference under `lib/` | Notice | Difference and rationale |
|---|---|---|
| `byteutils.c` | dsafa22, 2019, modified by fduncanh | The C helpers use pointer offsets and assume little-endian hosts. `wire.rs` checks the remaining slice and decodes network order explicitly. |
| `httpd.c` | Juho Vähä-Herttua, 2011–2012, modified by fduncanh | The callback server removes connections on parser errors. The probe sends a fixed 400 for a complete invalid header, then closes without interpreting any buffered tail. |
| `http_request.c` | Juho Vähä-Herttua, 2011–2012, modified by fduncanh | Its llhttp callbacks accumulate bodies and support upgrades. The probe parses one bounded RTSP header and never switches protocols. |
| `http_response.c` | Juho Vähä-Herttua, 2011–2012 | `http_response_finish` conditionally adds a zero length for empty content. Probe replies always state `Content-Length: 0` for unambiguous framing. |
| `raop_handlers.h` (`raop_handler_options` only) | Juho Vähä-Herttua, 2018, modified by fduncanh | The reference advertises additional methods. The probe lists only OPTIONS because no other handler is implemented. |

**Integration blocked on #1:** the M0 reference build, fixture manifest/comparison runner and configuration/diagnostics changes are not in this base. Land M0 first, check the listener against `serve`, rerun T0 and T1 together, then compare valid probes with the pinned reference using the M0 runner. Keep negative framing tests local to openplayd. No reference run, reviewer approval, hardware result or platform parity is claimed.

## Proposed body policy (2.3), not enabled

A separate reviewed change to `rtsp-control` would be required before accepting any payload. For a first bounded experiment:

- Allow only RTSP `SET_PARAMETER` with `Content-Type: text/parameters` to carry **1–4096 bytes**. This limits the initial scope to small text controls, not artwork or media. OPTIONS, other methods and unknown targets without an approved handler retain a zero-byte limit. Do not advertise SET_PARAMETER until its handler and tests exist.
- Keep the independent 16,384-byte header cap. Require a single decimal Content-Length for a body. Reject overflow, duplicates, Transfer-Encoding, unsupported types or over-limit declarations with 400 and close **before** allocating or reading a body.
- Read exactly the declared count under a single 15-second body deadline. EOF or timeout ends the connection without dispatch. Test split bodies, pipelining, 0/1/4096/4097 bytes, and invalid declarations followed by a probe before enabling the exception.
