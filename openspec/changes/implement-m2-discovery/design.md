## Context

[M2 task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery) implements the [receiver-discovery design](../add-receiver-discovery/design.md). The [issue #3](https://github.com/zexianchoo/openplayd/issues/3) prerequisite [#2](https://github.com/zexianchoo/openplayd/issues/2) is absent here. The [T2 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) can be exercised in isolation, not certified.

## Goals / Non-Goals

Test discovery independently of client threads and RTSP framing. No CLI parser, signal mechanism, authentication, playback, default multicast or device compatibility claim in this slice.

## Decisions

- Compile `src/discovery/` only with `--features discovery`. Building it does not advertise. The future caller passes explicit flag presence and an optional parsed socket address to `AdvertisedListener::bind`. No options returns `Ok(None)`, leaving the existing loopback listener in control. A partial pair is an error, not a fallback.
- Match one active, non-point-to-point local IP and nonzero interface index before binding. Require a numeric scope for IPv6 link-local. Verify the kernel endpoint again after binding and recheck the interface after registration. Port zero selects the kernel-assigned port.
- Build one `_airplay._tcp.local.` service for the bound IP and port, with no TXT capabilities or automatic addresses. Disable the daemon's default selections, enable just that IP and index, verify sole joined membership and constrain the record by index and family before queuing it. A matching local announcement must arrive within the five-second startup budget. On error, conflict or timeout, request removal of any queued record and shut down the private daemon.
- A single guard owns the listener and registration. Nonblocking accept returns blocking client streams for the transport. On explicit shutdown, withdraw once before closing TCP, allowing one second each for unregister and daemon shutdown acknowledgements. Drop is best effort. A failed interface recheck shuts the listener down, never moves the service.

## Backend and provenance review

[Source map](../migrate-uxplay-to-rust/design.md#source-map-and-order), FDH2/UxPlay `df67c212a433cf6dda3676dd40c097900d24e645`: `lib/dnssd.c` (Juho Vähä-Herttua, 2011–2012) and `lib/dnssdint.h` (same author, 2012) carry LGPL-2.1-or-later notices and note fduncanh's 2022 modifications. This is an independent 2026-12-21 implementation, not an adaptation. No upstream code, RAOP service, identities or media TXT records were imported.

Locked `mdns-sd` 0.23.1 (Apache-2.0 OR MIT) and `if-addrs` 0.15.0 (MIT OR BSD-3-Clause) offer MIT terms. All 15 new packages in `cargo metadata --locked --all-features --format-version 1` list an MIT option. Retain dependency notices when distributing. The adapter uses the same IP/index selection on macOS and Linux (POSIX enumeration) and Windows (family-specific adapter indices). No platform DNS-SD helper process is needed. This is a source and metadata review, not runtime verification.

## Risks / Trade-offs

A dedicated daemon initially opens default memberships before the queued filters apply, with no service submitted. A registration acknowledgement does not prove packet delivery. Physical scope, multicast filtering, port sharing and cache expiry need separate checks. Interface polling leaves a detection interval. A name conflict during startup is a failure, not a silent rename.

## Migration Plan

Once #2 is integrated, connect the proposed `--advertise --bind <local-ip:port>` pair to the existing configuration and admission loop, call `check_interface` periodically even when idle, and call `shutdown` on graceful stop. Surface startup failures as nonzero exits. Use only an authorized trusted network: the probe has no access control. Roll back by omitting both options and restarting on loopback. See [evidence](evidence.md) for the manual gate.
