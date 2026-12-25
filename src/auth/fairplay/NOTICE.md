# FairPlay setup replies: provenance

Adapted on 2026-12-25 from [`rust-airplay` 0.3.2](https://crates.io/crates/rust-airplay/0.3.2) (GPL-3.0-or-later), which translated `lib/fairplay_playfair.c` from [UxPlay](https://github.com/FDH2/UxPlay), Copyright (C) 2018 Juho Vähä-Herttua, LGPL-2.1-or-later.

- `tables.rs` is copied with only its notice file reference changed. Its header and four replies are identical to those in UxPlay `026f9ba0`.
- `mod.rs` is rewritten around the same two replies. The stored handshake and the key unwrap are removed.

UxPlay's PlayFair library (`lib/playfair/`) is not included. The project owner approved FairPlay code for opt-in screen mirroring on 2026-12-25.
