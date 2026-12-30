## 9. M8 Native AirPlay pairing

[Issue #20](https://github.com/zexianchoo/openplayd/issues/20) · [Parent tasks 9.1–9.2](../migrate-uxplay-to-rust/tasks.md#9-m8-native-airplay-pairing) · [T8](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 9.1 Implement the [pairing provider](specs/pairing-provider/spec.md). Record provider review and approved wire limits, integrate opt-in session admission and pass bounded failure, isolation, timeout and shutdown regressions.
- [ ] 9.2 Verify [native sender pairing](specs/pairing-device/spec.md) on an authorized network after T2 and 9.1. Attach separate iPhone and Mac results and compare observable outcomes with the pinned reference.

## Evidence

### Task 9.1, simulated only

Merged in [PR #23](https://github.com/zexianchoo/openplayd/pull/23) after independent review of `d5b2ccc` and passing CI on Linux, macOS and Windows.

The [provider review](provider-review.md) accepts `cidermill-airplay` 0.10.0 for pairing with conditions. The [wire contract](specs/rtsp-control/spec.md) lists the allowed routes and limits. `openplayd --native --bind IP:PORT` joins both to the session registry when built with `--features discovery,pairing`.

| Check | Shows |
| --- | --- |
| `cargo test --locked --features pairing --test pairing` | Deadline edges, two owners, cancellation, reconnect, PIN limits and no secrets in logs, on a virtual clock |
| `cargo test --locked --features discovery,pairing --test native` | Pairing, encrypted `/info`, 501 for session routes, fresh PIN on reconnect, plaintext after pairing and predictable keys refused, over loopback TCP |
| `cargo test --locked` | The default probe and `--receive` are unchanged |

The peer in both pairing suites is the same crate's sender, so they show self-consistency, not Apple interoperability. Trust lasts for one connection. A sender that pairs on one connection and verifies on another will be asked for a PIN again, which T8 must check. The encrypted channel serves `/info` only. Every other request gets 501 and closes until M9 adds a session contract.

### Independent client, December 23, 2026

`scripts/check_pairing.py` pairs using pyatv 0.18.0's client cryptography, which shares no code with the Rust provider. On macOS 27.3 arm64, bound to a private VM bridge, it paired with the displayed PIN, verified, exchanged encrypted `/info`, and was refused media, a wrong PIN and a reconnect without a new PIN. An equivalent client also paired from a Linux guest over that bridge. Raw mDNS queries from the guest and macOS `dns-sd` both found the receiver.

This is stronger than the same-crate tests but still not an Apple sender. A shared bridge on one Mac is not the T2 second-host LAN test.

It also found that mdns-sd hides failed sends. With macOS Local Network access denied, the receiver reported that it was running but no other device could see it. Startup now sends one multicast packet first and exits with an explanation if that fails.

### macOS AirPlay discovery, December 23, 2026

macOS 27.3's own AirPlay service found the receiver and discarded it, logging "Ignoring device found without pairing ID". Six test records on a private bridge isolated the cause. The three with `psi` passed that check and the three without it did not. `pi` case and `gid` made no difference. The receiver now publishes `psi`.

With `psi`, the cache still logs the receiver as "non-cacheable" and creates no endpoint for it. Publishing `psi` alone does not get the receiver listed.

Throwaway records with different `features` words, published from a Linux guest on the private bridge, show why. macOS logged `Created APEndpoint-AP` in these cases:

| Added to pairing bits 46 and 48 | Endpoint |
| --- | --- |
| Nothing | No |
| Bit 30 alone, 49 alone or 51 alone | No |
| Bit 30 with one of 0 (video), 7 (screen), 9 (audio) or 49 (video v2) | Yes |
| Bits 49 and 51 | Yes |
| Bit 30 with one of 1, 5, 11 or 27 | No |

In every accepted word we tried, macOS had a media bit and either bit 30 (unified advertiser info) or bit 51 (unified pairing with MFi). Bit 14, which the provider review links to `/fp-setup`, was not needed.

The receiver still advertises only bits 46 and 48. Bit 51 claims MFi authentication, which we do not have. Media bits need a working media route, which is M9. So this macOS version is not expected to offer the M8 receiver, and task 9.2 needs M9's screen route. The [experiment](provider-review.md#m9-mirroring-without-fairplay) has since run on a temporary probe. See [task 9.2](#task-92).

An endpoint in the log is not proof that a picker lists the receiver or that a sender will pair. iOS was not part of this December 23 test.

[Provider conditions](provider-review.md#conditions-for-m8):

| Condition | State |
| --- | --- |
| 1 | Met for pairing builds. The later `mirroring` feature turns on the provider's `mirror` feature, which this condition says to leave off. See the [update](provider-review.md#update-december-25-2026) |
| 2–6, 9 | Met |
| 7. Own limits and deadlines | Met. Review of `541d60e` found that pipelined `/info` requests could outlive the pairing deadline. Fixed, with regressions for pairing deadline, grant expiry and slow readers. At most 32 connections |
| 8. Predictable keys, upstream reports | Keys refused. Upstream reports not sent |
| 10. Real iPhone and Mac | Open, task 9.2. One Mac paired with a temporary probe and with `--mirror`, not with `--native` |

### Task 9.2

**Open.** One real Mac has paired with a temporary probe on the `m9/probe` branch and with [`--mirror`](../implement-m9-mirroring/tasks.md#--mirror-with-a-real-mac-december-25-2026). `--native` has not been shown to pair with an Apple device.

All runs below are from December 25, 2026. The Mac reported `AirPlay/1015.8.1`, and the receiver ran on that same Mac. The full notes are on [#20](https://github.com/zexianchoo/openplayd/issues/20), with runs 6, 7, 13 and 14 on [#21](https://github.com/zexianchoo/openplayd/issues/21).

| Run | Probe commit | Result |
| --- | --- | --- |
| Mac 2 | not recorded | The Mac asked for a 4-digit code after a 470 reply to `OPTIONS *`. It never sent `/pair-setup`. |
| Mac 3 | `f8df20a` | Adding feature bit 38 and a matching 4-digit PIN did not help. The Mac still used its older session. |
| Mac 4 and 8 | not recorded | The advertised features choose the session. Bit 40 selects the modern one, which opens with `GET /info`. |
| Mac 5 | `e873910` | **First pairing.** The Mac logged `Pair setup with client succeeded` and the connection switched to encryption. The Mac then closed it. |
| Mac 9 | not recorded | With bits 7, 30, 40, 46 and 48, a 4-digit PIN paired and a 6-digit PIN failed. The Mac's request listed both lengths as supported. |
| Mac 14 | `e7aa503` | Paired with a 4-digit PIN and went on to [mirror](../implement-m9-mirroring/tasks.md#evidence). |
| iPhone, several | not recorded | The iPhone (`AirPlay/1005.13.1`) connected over Wi-Fi. With a 200 reply to `OPTIONS *` it closed. With 470 it asked for a code, then asked again. It never sent a pairing request. |

These runs do not complete 9.2:

- `--native` differs from the probe. It advertises only bits 46 and 48, uses 6-digit PINs and answers `OPTIONS *` with 200. The [design](design.md#status-december-25-2026) lists the open questions.
- No iPhone paired during these early probes. A [later iPhone mirroring trial](../implement-m9-mirroring/tasks.md#physical-iphone-to-mac-december-29-2026-utc) passed PIN pairing and visible video on a Mac, not the pairing-only mode.
- Cancelling, disconnecting, reconnecting, stop times and a comparison with UxPlay are not recorded.
- The sender and receiver were the same Mac. T2 second-host discovery is still outstanding.

Existing [synthetic T3 results](../implement-m3-sessions/evidence.md) are a regression baseline, not T8 acceptance. Record the first blocked step for each unsupported combination in [COMPATIBILITY.md](../../../COMPATIBILITY.md).

### Task 9.1, local PIN prompt visibility (2026-12-30)

On macOS arm64, based on `5373670`, the new tests first failed because the event API was absent. With `--features direct`, seven focused checks passed: one exact diagnostic-output test, four loopback native tests and two provider tests. They cover setup completion before verification, repeated display, malformed setup, timeout, disconnect, encrypted requests, restart and log redaction. The two fixed stderr lines carry no PIN or sender data. Consumers must clear their counts on EOF or process death. These are not device or desktop tests; 9.2 remains open.
