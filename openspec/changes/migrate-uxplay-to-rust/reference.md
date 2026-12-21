# M0 reference · issue #1

[FDH2/UxPlay v1.73.7](https://github.com/FDH2/UxPlay/tree/df67c212a433cf6dda3676dd40c097900d24e645) at `df67c212a433cf6dda3676dd40c097900d24e645` is the [frozen baseline](design.md).

## Reference build record

**Built and CLI-tested, 2026-12-21, macOS 27.3 arm64.** The external scratch build resolved the original missing-toolchain blocker. The [pinned source archive](https://codeload.github.com/FDH2/UxPlay/tar.gz/df67c212a433cf6dda3676dd40c097900d24e645) had SHA-256 `168de53ed688f87c4022d79357ce91f9608ad5c53236bff95134d19b88efeb3f`. All 89 regular files matched the archive byte-for-byte after the build. No source edits, system installs, vendoring or linking into openplayd.

- CMake 3.31.6 (scratch-local wheel), Unix Makefiles, AppleClang C/C++ 21.0.0.21000503, macOS SDK 27.3. No build type or deployment target override.
- CMake detected static libplist 2.8.1 and OpenSSL libcrypto 3.6.3, GLib 2.88.1 and GStreamer core, SDP, video and app 1.28.10. The read-only GStreamer SDK also reported plugins-base 1.28.10 via pkg-config. These are build inputs, not a playback or plugin test. No sender or rendering backend was exercised.
- Effective target flags from generated `flags.make`: `-arch arm64 -isysroot <macOS 27.3 SDK>` on all three targets. Executable: `-std=gnu++11 -DGST_MACOS`. Airplay C library: `-O2 -DNOHOLD -DPLIST_210 -DPLIST_230 -DSYS_ENDIAN_H`. Renderer C target: no additional defines or optimization flags.

Reproduction in separate scratch only: unpack the pin into `src`. Build the libplist 2.8.1 release using `./configure --prefix="$PLIST" --without-cython --enable-static --disable-shared`, `make -j3` and `make install` with **only a scratch prefix**. Set `OPENSSL` to the existing OpenSSL 3 prefix and `GST` to the read-only SDK prefix. Use the scratch CMake executable:

```sh
export PKG_CONFIG_PATH="$PLIST/lib/pkgconfig:$OPENSSL/lib/pkgconfig:$GST/lib/pkgconfig"
export GSTREAMER_ROOT_DIR="$GST/lib"
cmake -S src -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON \
  -DCMAKE_PREFIX_PATH="$PLIST;$OPENSSL;$GST" -DCMAKE_BUILD_RPATH="$GST/lib"
cmake --build build --parallel 3
```

Only the documented informational switches were run. See the [sandboxed CLI comparison](../implement-m0-reference/tasks.md#isolated-cli-comparison) for exit codes and output. The [original T0 result](testing.md#m0-lifecycle-evidence) and integrated loopback replay remain specification-only, not UxPlay server parity.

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
