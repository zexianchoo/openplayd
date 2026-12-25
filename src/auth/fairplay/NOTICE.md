# FairPlay key unwrap: provenance

Copied from [`rust-airplay` 0.3.2](https://crates.io/crates/rust-airplay/0.3.2) (GPL-3.0-or-later), with only module paths changed. That crate translated it from C carried by [UxPlay](https://github.com/FDH2/UxPlay):

| File | C source | Copyright | License |
| --- | --- | --- | --- |
| `mod.rs`, `tables.rs` | `lib/fairplay_playfair.c` | Juho Vähä-Herttua, 2018 | LGPL-2.1-or-later |
| `playfair/*` | `lib/playfair/*` | EstebanKubata, PlayFair | GPL-3.0 |

UxPlay calls the legal status of the PlayFair library unclear. The project owner approved its use on 2026-12-25.

Checked on 2026-12-25 against the C at UxPlay `026f9ba0`: 20,000 random inputs across all four modes gave identical keys, and the four fixed replies are identical.
