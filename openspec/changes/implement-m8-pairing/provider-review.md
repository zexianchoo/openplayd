# Provider review: cidermill-airplay 0.10.0

Reviewed 2026-12-24 for [task 9.1](tasks.md) and [issue #20](https://github.com/zexianchoo/openplayd/issues/20), against the [design](design.md).

## Verdict

- **M8 pairing: accept with conditions.** The HAP receiver pairing code is sound enough to integrate behind an explicit opt-in. All [conditions](#conditions-for-m8) must hold before native mode can be enabled.
- **M9 mirroring from an iPhone or Mac: not provided.** This crate cannot key an Apple sender's mirror stream without a FairPlay unwrap supplied from outside, which our design excludes. Do not start native M9 on this provider until the [experiment](#m9-mirroring-without-fairplay) below succeeds.

This is a source review with local tests. No Apple device was used. No evidence was found that a real iPhone or Mac has paired with this crate's receiver.

## Update, December 25, 2026

The review below is kept as written on December 24. These points have changed since:

- **The experiment ran on a temporary probe, with a Mac only.** Without bit 14 the Mac paired but would not mirror. With bit 14 it sent `/fp-setup`, started a type 110 screen stream and sent no `ekey`. See the [M9 evidence](../implement-m9-mirroring/tasks.md#evidence). No iPhone reached this point.
- **FairPlay is no longer excluded for M9.** The owner approved a [limited exception](../implement-m9-mirroring/design.md#fairplay-setup-and-mirror-keys) for screen mirroring.
- **A real Mac has paired with this crate's receiver code,** in the probe and with a 4-digit PIN. The crate's default 6-digit PIN failed there. This is not a result for `main`.
- **Condition 1 no longer holds for every build.** The `mirroring` feature turns on the crate's `mirror` feature. Our [frame reader](../../../src/media/sealed.rs) uses its packet header and H.264 parsing, but supplies its own video decryption. Pairing-only builds still leave `mirror` off.

## What was reviewed

| Item | Value |
| --- | --- |
| Crate | `cidermill-airplay` 0.10.0, SHA-256 `33a42eed6e8e27da796136b509ec51cd77bb8d216a126a34edcc573d9c01bc29` |
| Identity | The reviewed tree is identical to the crates.io download. crates.io records trusted publishing from GitLab `timrs2998/cidermill-airplay` at `6ec04de43575157066b5f8bc278af17da04f52dd` |
| License | GPL-3.0-or-later, compatible with our GPL-3.0-only |
| Reference | UxPlay `df67c212a433cf6dda3676dd40c097900d24e645`, with `raop_handlers.h`, `mirror_buffer.c` and `dnssdint.h` matched by blob hash |

Paths below are relative to the crate's `src/` unless another project is named.

## Pairing findings

### Sound

- **SRP.** The 3072-bit group matches RFC 3526/5054. The legacy 2048-bit group equals the one in UxPlay `lib/srp.c`. The server rejects an empty, oversized or zero-mod-N `A` (`srp6a.rs:315-321`), compares the proof without early exit (`srp6a.rs:339`, `pairing.rs:923-932`) and is consumed by one attempt (`srp6a.rs:314`).
- **Controller authentication.** Pair-setup M5 and pair-verify M3 both check an Ed25519 signature, and an unknown controller is refused (`receiver/pairing.rs:388`, `557-567`).
- **Encryption gate.** Session requests on an unencrypted connection get 470 (`receiver/connection.rs:894-901`). Plaintext pipelined past pairing ends the connection (`receiver/connection.rs:734-739`).
- **PIN guessing.** PINs have six digits and last five minutes. Backoff starts after 3 failures, a source locks after 10 and the receiver locks after 50 in an hour (`receiver/pin.rs:46-90`). A wrong PIN is replaced.
- **Defaults.** Transient pairing, which uses a published PIN, is off (`receiver/config.rs:171`). Mirroring is off.
- **Panics.** The `expect` at `receiver/pairing.rs:323` is guarded at line 305. The `assert!` at `srp6a.rs:60` is guarded by the length check at line 315. No `unsafe` was found in `src/`.

### Gaps

| Severity | Finding | Evidence |
| --- | --- | --- |
| Medium | `PinPolicy` (PIN per session, one-time pairing) is stored but never enforced. Setting it changes nothing. | Only definitions, accessors and tests reference it: `receiver/pin.rs:125-186`, `receiver/config.rs:217`, `380` |
| Medium | `Debug` output of pairing outcomes and events contains the live PIN. | `receiver/pairing.rs:62-93`, `receiver/connection.rs:260-282`, confirmed by a probe |
| Medium | Reconnects can resume for 10 minutes by default. Our design requires a new decision on reconnect. | `receiver/resume.rs:41`, `receiver/config.rs:391-400` |
| Medium | The locked `ctutils` 0.4.3 is affected by RUSTSEC-2026-0385 (possible non-constant-time code) and is a runtime dependency. Fixed in 0.4.4. | OSV, `cargo tree -i ctutils` |
| Low | The changelog says pairing secrets are wiped on drop. The receiver's PIN, SRP session key, SRP verifier and pair-verify shared secret are not. Finished `SessionKeys` are. | `receiver/pairing.rs:147-162`, `431-436`, `449-455`, `srp6a.rs:235-257` |
| Low | An all-zero X25519 key is answered instead of refused. The sender must still produce a trusted controller's signature over both ephemeral keys, so this alone does not grant access. | `receiver/pairing.rs:492-529`, confirmed by a probe |
| Low | Signatures use `verify`, not `verify_strict`. | `receiver/pairing.rs:444` |
| Low | Big-integer exponentiation is variable-time. The crate documents this. | `srp6a.rs:20-21` |
| Low | A repeated, abandoned M1 costs SRP work and is never counted as a failure. It reveals no PIN guess. 200 of 200 were answered. | Probe, `receiver/pin.rs:724-730` |
| Info | Body limits are 64 KiB before pairing and 16 MiB after, larger than our wire contract should allow. | `rtsp.rs:14-18` |

## M9 mirroring without FairPlay

**This crate: no, for Apple senders.** It accepts two kinds of mirror session (`receiver/connection.rs:1805-1860`):

1. Its own `cidermillMirror` marker, keyed from pairing with private labels (`mirror/key.rs:19-24`). Only this crate's sender uses it.
2. An Apple sender's wrapped `ekey`, which needs a host extension to unwrap. Without one the answer is 501. The crate states that it never unwraps `ekey` (`mirror/key.rs:8-10`) and its README says it will not accept a FairPlay implementation.

It also answers an unclaimed `/fp-setup` with 404 (`receiver/connection.rs:882-888`). The bundled iPhone-shaped session fixture performs `/fp-setup` right after pairing. That fixture is a remote-control and media session with no `ekey` and no type 110 stream, so it says nothing about mirroring.

**UxPlay: no.** It passes `ekey` through `fairplay_decrypt` before any video key exists (`lib/raop_handlers.h`, session SETUP).

**One lead exists.** `rairplay` 1.0.0 can key video from the pairing secret alone when the sender supplies no `ekey`: HKDF with `DataStream-Salt<streamConnectionID>`, then ChaCha20-Poly1305 with the 128-byte header as associated data (`src/streaming/processing/crypto.rs:147-182`, selection in `processing/mod.rs:39-66`).

| Question | State |
| --- | --- |
| Does the code path exist without `ekey`? | Yes, by source |
| Did it work with Apple senders? | Author-reported only. Issue #73 (February 2026) says screen sharing still worked while iOS audio did not. No capture or test vector was found |
| Is `/fp-setup` avoidable? | Unknown. That project still advertises feature bit 14 and answers `/fp-setup` with bundled playfair code. Its comment says the call happens but the media is not protected by it |
| Is it that project's default? | No. HomeKit pairing is commented out of the 1.0.0 defaults (`src/config/mod.rs:194`) |

**Experiment that decides M9**, needing a device and separate approval: advertise HomeKit pairing and screen mirroring with bit 14 clear, pair an iPhone and a Mac, then record only whether each requests `/fp-setup`, whether session SETUP contains `ekey`, and whether a type 110 stream is requested. If either sender insists on `/fp-setup` or `ekey`, native mirroring is blocked for it under our design. If neither does, we still need our own stream cipher, because this crate does not implement that scheme for video.

## Maturity

- First published 2026-10-16. 26 versions in about ten weeks, from one owner. 0.10.0 was published the day before this review and had 4 downloads. The API is still moving.
- The README discloses that code, tests and documentation were created with AI help, with human design decisions and validation. Tests written alongside the code can share its misunderstandings, so passing them is weak evidence of interoperability.
- The crate calls mirroring its least exercised part (`mirror/mod.rs:10-12`).
- The default runtime tree has 58 dependencies, all under permissive licenses (MIT, Apache-2.0, BSD-3-Clause, Unicode-3.0, or Unlicense as an alternative to MIT). The `serde_json` advisories RUSTSEC-2026-0649, 0650 and 0659 affect development dependencies only. RUSTSEC-2026-0620 is already fixed in the locked `curve25519-dalek` 5.1.0.
- The packaged test fixtures contain recorded `/fp-setup` exchange bytes. They are not compiled into the library. Do not copy them into this repository.

## Alternatives

| Crate | License | Why not for M8 |
| --- | --- | --- |
| `rairplay` 1.0.0 | GPL-3.0-only | Builds bundled playfair C code. Traces decrypted keys (`src/rtsp/handlers/mod.rs:189-196`). Default keychain uses a constant signing seed (`src/config/keychain/default.rs:17`). No PIN attempt limit found |
| `rust-airplay` 0.3.2 | GPL-3.0-or-later | Includes a playfair port in `src/playfair/`. Limits PIN attempts. First listed version 2026-10-24 |
| `shairplay` 0.13.0 | LGPL-3.0-or-later | FairPlay is on by default and its working iOS 18 mirroring depends on it (`AP2-STATUS.md`). No PIN attempt limit found in its pairing code |

These three were compared only on pairing safeguards and mirroring keys, not fully audited. Cidermill is the only one of the four without FairPlay code.

## Conditions for M8

1. Pin `=0.10.0` with default features only. Leave `legacy`, `mirror` and `raop-rsa` off. Review the diff before any upgrade.
2. Lock `ctutils` to 0.4.4 or later.
3. Keep transient pairing off, set no fixed PIN, and call `resume(false)`.
4. Use a volatile controller store scoped to the current authorization, and discard it on disconnect. Do not rely on `PinPolicy`.
5. Share one `PinGate` across connections and call `set_peer_ip` for each, otherwise all senders share one failure count.
6. Never format provider events, outcomes or errors into logs. Add a canary test that a PIN and controller identifier do not appear in captured output.
7. Enforce our own smaller header and body limits, deadlines and connection cap before bytes reach the provider. The fixture shows an iPhone opening eight connections, so choose the cap deliberately.
8. Refuse an all-zero pair-verify key in the adapter, or get the check added upstream. Report the `PinPolicy`, `Debug` and wiping gaps upstream.
9. Keep the provider behind our own interface so it can be replaced.
10. Pass T8 with a real iPhone and a real Mac before claiming support for either.

## Evidence

Run on macOS in a scratch copy with cargo 1.100.1:

| Check | Result |
| --- | --- |
| `cargo test --locked --features legacy,mirror` | 1105 passed, 0 failed, including 3 probes added for this review |
| Probe: all-zero X25519 key in pair-verify M1 | Answered with M2 and no error |
| Probe: `Debug` of the PIN outcome | Contains the PIN |
| Probe: 200 abandoned M1 requests | 200 answered, no lockout |

Not done: device tests, fuzzing, timing measurements, or an independent cryptographic audit. The probes are not part of this repository.
