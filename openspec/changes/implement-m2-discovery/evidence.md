# [Issue #3](https://github.com/zexianchoo/openplayd/issues/3) · [task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery) · [T2](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

2026-12-21, macOS 27.3 arm64, stable rustc 1.100.1. Specification-only, not a reference comparison. Original isolated implementation `f8829aa` (base `0d8e7d1`). Owned fixtures are inline in `src/discovery/tests.rs` and `src/discovery/mdns.rs`, with documentation IPs, synthetic indices and ephemeral loopback TCP. No external sender, daemon, native media backend or random seed.

## Offline checkpoints

| Case / command | Observed result |
| --- | --- |
| Baseline `cargo test --locked` | 7 passed before M2. |
| `cargo test --locked --features discovery discovery::tests` | Red before implementation: missing selection and listener APIs. Then 8 passed, including occupied port, registration denial, interface changes, stop and exact OPTIONS response. |
| `cargo test --locked --features discovery --lib discovery::` | First combined run exposed `WouldBlock` after client connect. Bounded the accept retry. All 11 cases then passed 100 consecutive runs of the filtered test binary, including record construction, IP/index pinning and synthetic announcement events. No multicast backend launched. |
| `cargo clippy --locked --all-targets --features discovery -- -D warnings` | Passed locally. |
| `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo test --locked --test control` | Formatting and lint clean, 7 default tests passed including 6 control cases. |
| `cargo test --locked --features discovery` | 18 passed (7 existing plus 11 discovery). |
| `python3 scripts/check_agents.py` | 11 staged components covered. |
| `openspec validate --all --strict --no-interactive` | First pass rejected a separate Verification section. Moved the commands into the offline requirement. Rerun passed all 4 items. |

## Combined daemon follow-up (base `f3f08dd`)

The combined worktree contains the M0 configuration and M1 transport. The pre-integration CLI test rejected a valid opt-in pair and the loopback process test observed an unsuccessful SIGINT exit with 32 active clients. Process tests use only the owned child PID, never a process group.

2026-12-21, macOS arm64. `cargo fmt --check` passed. For each configuration (default, then `--features discovery`) the following passed:

- `cargo build --locked --bin openplayd` and `cargo clippy --locked --all-targets -- -D warnings`.
- `cargo test --locked`: 66 default, 77 with discovery. The three `discovery_process` cases checked fixed rejection diagnostics, idle SIGINT and immediate port reuse, 32 concurrent OPTIONS probes, rejection of the 33rd, and successful SIGINT with clients still connected. All actual sockets were loopback. The 11 discovery library cases exercised synthetic registration, interface changes and withdrawal.
- `python3 scripts/compare_m0.py` and `python3 scripts/compare_m0.py --default-port`: both matched the T0 fixture for both builds (invalid arguments, bind, occupied port, OPTIONS, termination, same-port restart and diagnostics).

## Trusted LAN attempt, December 28, 2026

**Failed before publication.** T2 / #3, `c66348c70d01977ad6ede5249811febcab2a349f`, macOS 27.3 arm64, Rust 1.100.1. `cargo build --locked --offline --features discovery --bin openplayd`, debug binary SHA-256 `e5105206244d1c7599603ddf3c6fc593bd5f273b8f03ba231fda8870426a88a8`. This checks the probe specification, not UxPlay or Apple interoperability. No external media, seed or sender. Review pending.

On an authorized link, a Debian 13 guest over authenticated SSH used Avahi's IPv4 service browser for `_airplay._tcp` in `local`, filtering for `openplayd` before resolution. No unrelated records or raw diagnostics retained. The observer had a 40 s hard limit and explicitly freed its browser on exit.

1. Start `target/debug/openplayd --port 0`. No matching service in 2 s. SIGINT exited 0.
2. Hold a TCP listener on the selected private IPv4 address and an ephemeral port. Start `target/debug/openplayd --advertise --bind <address>:<port>`. Port refusal, exit 1 and no matching service in 1.5 s.
3. Release that port and repeat the explicit invocation. Expected one resolved service. Instead the daemon exited 1 in about 15 ms with the LAN announcement diagnostic. No matching record for 2 s. A local bind on the same endpoint then succeeded. The observer exited 0.

A second run with a temporary numeric error check on `check_multicast`'s `send_to` in `src/discovery/mdns.rs` confirmed macOS errno 65 (`EHOSTUNREACH`) sending the empty DNS header, **before** starting `mdns-sd`. The TCP bind, UDP source bind and multicast interface selection had succeeded. Same refusal, released port and clean observer exit. Instrumentation removed. The selected link was active and multicast-capable with a scoped route, but this does not identify the cause or establish that Local Network permission was denied. The operator should check Local Network access for the launching application before another authorized trial.

No successful registration, peer resolution, OPTIONS, interface change, withdrawal or cache timing. No network settings changed. [Parent task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery), the platform matrix and T2 remain open.

**Offline follow-up.** `cargo test --locked --features discovery` passed 190 tests, 2 ignored. `discovery::tests::registration_failure_preserves_error_and_closes_bound_port` injected `HostUnreachable` and `PermissionDenied` separately after a real loopback TCP bind. Each error reached the caller unchanged, with one registration attempt, no withdrawal and a reusable port. This fake registrar does not exercise multicast. `cargo clippy --locked --features discovery --all-targets -- -D warnings` passed.

## Two-host retry, December 29, 2026 UTC

**Passed for one trusted IPv4 LAN.** QA commit `f81bad1`, macOS 27.3 arm64, Rust 1.100.1. Build: `cargo build --offline --locked -j1 --features discovery --bin openplayd`. Debug SHA-256: `e7a0486c655ef9cdf6826526322559e1747f7ee5f549b45400645343e10b95ad`. The responsible terminal's Local Network switch was already on. No permission or routing changes were made. The earlier host-unreachable error did not recur; its cause remains unknown.

The Debian 13 observer ran `avahi-browse -rp _airplay._tcp`. No matching instance appeared during default loopback startup (2 s) or an occupied-port refusal (1.5 s, exit 1). Start `target/debug/openplayd --advertise --bind <selected-ipv4>:<unused-port>` on the Mac. Resolve the service on the observer, connect to the resolved endpoint, send OPTIONS with CSeq 841 and check the entire reply. Stop with SIGINT and repeat on the same port.

The first harness treated another browser event as an unexpected instance. Counting distinct service names instead revealed one service on two observer interfaces on the same LAN. Both resolved to the selected address and port in both cycles. Each TCP response was RTSP 200, matching CSeq, Public: OPTIONS only, zero-length body.

| Cycle | First resolution after launch | SIGINT to exit 0 | Peer removals after SIGINT |
| --- | --- | --- | --- |
| 1 | 996 ms | 4 ms | 1013 and 1148 ms |
| 2 | 801 ms | 4 ms | 1006 and 1030 ms |

After each stop the peer's TCP connection was refused and no announcement returned during a one-second observation. These are observer event timings over SSH, not packet or cache-expiry measurements. No independent off-link observer, live interface loss, other receiver OS or Apple sender was tested here. The rest of T2 stays open.

## Remaining manual procedure

After separate authorization on a trusted test LAN, record the receiver and observer OS versions, commit, sanitized interface and commands per the [evidence template](../migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case).

1. Confirm default startup has no advertisement. Request the explicit LAN pair on one selected interface. Check for one service instance there and none on another link. Count instances, not repeated mDNS packets.
2. From another host browse and resolve `_airplay._tcp.local.`. Compare the resolved address and port with the actual listener. Send the [README probe](../../../README.md#try-it) to that endpoint and require 200, matching CSeq and only OPTIONS. Record registration, resolution and TCP outcomes separately.
3. Repeat with an occupied port and a changed interface. Expect no publication on bind failure and no migration on change. On graceful stop, record the local withdrawal request before listener close and measure peer record disappearance separately. A cached result after stop is not proof of a live registration. Check for fresh announcements and TCP reachability before classifying delay or failure.
