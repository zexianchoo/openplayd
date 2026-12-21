# Source and dependency inventory for #8

December 21, 2026. Integration tree `a14d95e`. Scope: [M0 through M6 source mapping](../migrate-uxplay-to-rust/design.md#source-map-and-order), not a binary release. These entries record declarations and authorship, not a distribution approval.

## Upstream references

Source root: [FDH2/UxPlay v1.73.7](https://github.com/FDH2/UxPlay/tree/df67c212a433cf6dda3676dd40c097900d24e645). Append each path below to that tree. The original archive checksum was rechecked against the [build record](../migrate-uxplay-to-rust/reference.md). Each row is a reference for an independently written Rust component or interface, not a file shipped or linked by openplayd. No modification of the upstream files or transfer of their source notices into Rust was recorded. Do not reuse this classification for a future adaptation. Record its actual changes, dates and retained notices separately before merging. Generated parsing, protected playback and deferred recording/display sources are outside this ledger and are not part of the port.

Names abbreviated in the table: J = Juho Vähä-Herttua, F = Florian Draschbacher, Z = Jaslo Ziska. The third column lists explicit fduncanh modification years, where given. Blank cells are not claims of no other contributors. These are header summaries, not substitutes for original notices.

| Reference path | Copyright / attribution | fduncanh modifications | Header license |
| --- | --- | --- | --- |
| `lib/airplay_video.c` | fduncanh 2024 |  | LGPL-2.1-or-later |
| `lib/airplay_video.h` | fduncanh 2024 |  | LGPL-2.1-or-later |
| `lib/byteutils.c` | dsafa22 2019 | 2021-23 | LGPL-2.1-or-later |
| `lib/byteutils.h` | dsafa22 2019 |  | LGPL-2.1-or-later |
| `lib/compat.c` | F. Duncanh 2024 |  | LGPL-2.1-or-later |
| `lib/compat.h` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/crypto.c` | F 2019, Z 2020 | 2021-22 | GPL-3.0-or-later |
| `lib/crypto.h` | F 2019, Z 2020 |  2023 | GPL-3.0-or-later |
| `lib/dnssd.c` | J 2011-12 | 2022 | LGPL-2.1-or-later |
| `lib/dnssd.h` | J 2012 |  | LGPL-2.1-or-later |
| `lib/dnssdint.h` | J 2012 | 2022 | LGPL-2.1-or-later |
| `lib/fcup_request.h` | fduncanh 2022 |  | LGPL-2.1-or-later |
| `lib/global.h` | J 2012 | 2021-22 | LGPL-2.1-or-later |
| `lib/http_handlers.h` | fduncanh 2024 |  | LGPL-2.1-or-later |
| `lib/http_request.c` | J 2011-12 | 2021 | LGPL-2.1-or-later |
| `lib/http_request.h` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/http_response.c` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/http_response.h` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/httpd.c` | J 2011-12 | 2022-26 | LGPL-2.1-or-later |
| `lib/httpd.h` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/logger.c` | J 2011-12 | 2023-25 | LGPL-2.1-or-later |
| `lib/logger.h` | J 2011-12 | 2023 | LGPL-2.1-or-later |
| `lib/mirror_buffer.c` | dsafa22 2019 | 2022 | LGPL-2.1-or-later |
| `lib/mirror_buffer.h` | dsafa22 2019 | 2022 | LGPL-2.1-or-later |
| `lib/netutils.c` | J 2011-12 | 2022 | LGPL-2.1-or-later |
| `lib/netutils.h` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/pairing.c` | J 2018, Z 2020 | 2021, 2023 | LGPL-2.1-or-later |
| `lib/pairing.h` | J 2018, Z 2020 |  | LGPL-2.1-or-later |
| `lib/raop.c` | J 2011-12 | 2021-23 | LGPL-2.1-or-later |
| `lib/raop.h` | J 2012-15 | 2021-25 | LGPL-2.1-or-later |
| `lib/raop_buffer.c` | J 2011-12 | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_buffer.h` | J 2011-12 | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_handlers.h` | J 2018 |  | LGPL-2.1-or-later |
| `lib/raop_ntp.c` | dsafa22 2019, Joakim Plate 2014, modified by F | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_ntp.h` | dsafa22 2019, modified by F | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_rtp.c` | J 2011-12 | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_rtp.h` | J 2011-12 | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_rtp_mirror.c` | dsafa22 2019 | 2021-23 | LGPL-2.1-or-later |
| `lib/raop_rtp_mirror.h` | dsafa22 2019 | 2021-23 | LGPL-2.1-or-later |
| `lib/sockets.h` | J 2011-12 |  | LGPL-2.1-or-later |
| `lib/srp.c` | Tom Cocagne 2010, 2013 |  | MIT |
| `lib/srp.h` | Tom Cocagne 2010, 2014 |  | MIT |
| `lib/stream.h` | dsafa22 2019 | 2022-23 | LGPL-2.1-or-later |
| `lib/threads.h` | J 2011-12 | 2022 | LGPL-2.1-or-later |
| `lib/utils.c` | J 2011-12 | 2021-22 | LGPL-2.1-or-later |
| `lib/utils.h` | J 2011-12 | 2021-22 | LGPL-2.1-or-later |
| `renderers/audio_renderer.c` | F 2019, F. Duncanh 2021-23 |  | GPL-3.0-or-later |
| `renderers/audio_renderer.h` | F 2019, F. Duncanh 2021-23 |  | GPL-3.0-or-later |
| `renderers/video_renderer.c` | F 2019, F. Duncanh 2021-24 |  | GPL-3.0-or-later |
| `renderers/video_renderer.h` | F 2019, F. Duncanh 2021-23 |  | GPL-3.0-or-later |
| `uxplay.cpp` | F 2019, F. Duncanh 2021-23 |  | GPL-3.0-or-later |

## Locked Rust components

`cargo metadata --locked --offline --all-features --format-version 1` listed the GPL-3.0-only root and 81 other packages across build, platform and optional dependencies. Match each declaration, version and Cargo.lock source/checksum when comparing a later candidate. Slash expressions are recorded verbatim. Do not discard the Unicode component or the LLVM exception.

| Package declaration | Packages |
| --- | --- |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | `unicode-ident@1.0.27` |
| `Apache-2.0 OR MIT` | `atomic_refcell@0.1.14`, `autocfg@1.5.2`, `equivalent@1.0.3`, `fastrand@2.5.0`, `indexmap@2.15.0`, `mdns-sd@0.23.1`, `pin-project-lite@0.2.19` |
| `Apache-2.0 WITH LLVM-exception` | `target-lexicon@0.13.5` |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | `wasi@0.11.1+wasi-snapshot-preview1` |
| `Apache-2.0/MIT` | `flume@0.12.0` |
| `MIT` | `block2@0.6.2`, `cfg_aliases@0.2.2`, `gio-sys@0.22.11`, `glib@0.22.11`, `glib-macros@0.22.11`, `glib-sys@0.22.11`, `gobject-sys@0.22.9`, `gstreamer-app-sys@0.25.4`, `gstreamer-base-sys@0.25.4`, `gstreamer-sys@0.25.4`, `mio@1.2.6`, `muldiv@1.0.1`, `nix@0.32.0`, `objc2@0.6.5`, `objc2-encode@4.1.0`, `slab@0.4.12`, `socket-pktinfo@0.4.3`, `spin@0.9.9`, `version-compare@0.2.2`, `winnow@1.0.5` |
| `MIT OR Apache-2.0` | `bitflags@2.13.2`, `cfg-expr@0.20.11`, `cfg-if@1.0.5`, `ctrlc@3.5.4`, `either@1.19.0`, `futures-channel@0.3.34`, `futures-core@0.3.34`, `futures-executor@0.3.34`, `futures-macro@0.3.34`, `futures-sink@0.3.34`, `futures-task@0.3.34`, `futures-util@0.3.34`, `gstreamer@0.25.4`, `gstreamer-app@0.25.2`, `gstreamer-base@0.25.4`, `hashbrown@0.17.2`, `heck@0.5.0`, `itertools@0.15.0`, `kstring@2.0.5`, `libc@0.2.192`, `lock_api@0.4.14`, `log@0.4.35`, `num-integer@0.1.47`, `num-rational@0.4.2`, `num-traits@0.2.19`, `pastey@0.2.3`, `pkg-config@0.3.34`, `proc-macro2@1.0.107`, `quote@1.0.47`, `scopeguard@1.2.0`, `serde_core@1.0.230`, `serde_derive@1.0.230`, `serde_spanned@1.1.3`, `smallvec@1.16.7`, `socket2@0.6.7`, `static_assertions@1.1.0`, `syn@3.0.10`, `system-deps@9.0.1`, `thiserror@2.0.21`, `thiserror-impl@2.0.21`, `toml@1.2.3+spec-1.1.0`, `toml_datetime@1.1.3+spec-1.1.0`, `toml_parser@1.1.7+spec-1.1.0`, `toml_writer@1.2.0+spec-1.1.0`, `windows-link@0.2.1`, `windows-sys@0.61.2` |
| `MIT OR BSD-3-Clause` | `if-addrs@0.15.0` |
| `MIT/Apache-2.0` | `option-operations@0.6.1` |
| `Unlicense OR MIT` | `memchr@2.8.4` |
| `Zlib OR Apache-2.0 OR MIT` | `dispatch2@0.3.1` |

## Remaining distribution checks

- Cached packages for block2, dispatch2, objc2 and objc2-encode declare licenses but have no top-level file named LICENSE, LICENCE, COPYRIGHT or COPYING. Resolve their applicable notice text from the matching upstream revisions before distribution. A named file in another package is not verification of its contents.
- Rust binding metadata does not cover GStreamer itself, GLib, loaded plugins, codecs or externally installed FFmpeg. Reconcile the actual native libraries and plugins per target with the [backend review](../implement-m5-video/design.md). The CLI test tools are not included in a receiver bundle here.
- There is no packaged artifact in this change. Inspect notices, source, instructions and credits in the actual distribution before sign-off. T7 and hardware checks remain independent gates.
