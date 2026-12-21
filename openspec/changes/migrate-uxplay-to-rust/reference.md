# M0 reference · issue #1

[FDH2/UxPlay v1.73.7](https://github.com/FDH2/UxPlay/tree/df67c212a433cf6dda3676dd40c097900d24e645) at `df67c212a433cf6dda3676dd40c097900d24e645` is the [frozen baseline](design.md).

## Reference build record

**Blocked, 2026-12-21 (macOS 27.3 arm64).** The unmodified reference must be built separately, outside this worktree. Neither `cmake` nor `gst-inspect-1.0` was on PATH and `pkg-config --modversion gstreamer-1.0` found no package. No UxPlay binary was built or run. The [T0 result](testing.md#m0-lifecycle-evidence) is specification-only.

The [v1.73.7 release](https://github.com/FDH2/UxPlay/releases/tag/v1.73.7) supplies an RPM recipe (`uxplay.spec`), not a measured binary baseline. It lists GCC/G++, CMake, pkg-config, OpenSSL, libplist, DNS-SD compatibility, GStreamer and base plugin development packages. Use the [pinned build file](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/CMakeLists.txt#L1-L9) minimum of CMake 3.13 and C++11 rather than the recipe's lower CMake minimum.

Intended comparison profile: unmodified pin, default CMake options, no local receiver settings. Still needed from an authorized isolated reference environment: actual OS/arch, compiler and effective flags, backend and plugin versions, sender version if applicable, and reviewed normalized results. Do not launch UxPlay as part of openplayd tests.

## Startup defaults and deliberate differences

Source inspection of `uxplay.cpp`, without startup overrides. These are not CLI aliases or parity results.

| Area | UxPlay | openplayd M0 policy |
|---|---|---|
| Options | `-rc` selects a file, otherwise search `$UXPLAYRC`, `~/.uxplayrc`, `~/.config/uxplayrc` in order. Apply file options before CLI arguments. | Explicit CLI only, no implicit receiver settings. |
| Identity | `UxPlay` plus hostname (`-n` changes name, `-nh` omits suffix). Attempts RAOP and AirPlay DNS-SD registration. | No advertisement or receiver identity. |
| Ports | TCP and UDP triples start at zero. Bare `-p` selects legacy TCP 7000/7001/7100 and UDP 6000/6001/7011. `-p n` selects three consecutive ports per transport. | One TCP listener at `127.0.0.1:7000`, at most 32 connections. `--port N` changes only the port, including 0 for OS allocation. |
| Diagnostics | INFO, debug off. The executable's log function writes to stdout. | Fixed stderr diagnostics to avoid exposing input. |
| Receiver | PIN/password controls off. Audio and video enabled with automatic sinks. H.265, HLS and recording off. | Bodyless RTSP probe supporting OPTIONS only, no authentication or playback. |

## M0 provenance ledger

All rows reviewed 2026-12-21 at the pin above. Reference only: no upstream code copied, adapted or modified. Destinations describe responsibilities under `src/`, not ports of the files. The independent Rust project is GPL-3.0-only.

| Pinned source | Copyright and modification notices | File license | Rust destination |
|---|---|---|---|
| [uxplay.cpp](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp) | RPiPlay © 2019 Florian Draschbacher. UxPlay modifications © 2021-23 F. Duncanh | GPL-3.0-or-later | `main.rs`, `config.rs`, `diagnostics.rs` |
| [lib/logger.c](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/lib/logger.c) | © 2011-2012 Juho Vähä-Herttua. Modified by fduncanh 2023-25 | LGPL-2.1-or-later | `diagnostics.rs` |
| [lib/logger.h](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/lib/logger.h) | © 2011-2012 Juho Vähä-Herttua. Modified by fduncanh 2023 | LGPL-2.1-or-later | `diagnostics.rs` |
| [lib/global.h](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/lib/global.h) | © 2012 Juho Vähä-Herttua. Modified by fduncanh 2021-2022 | LGPL-2.1-or-later | `config.rs` (receiver identity deferred) |
