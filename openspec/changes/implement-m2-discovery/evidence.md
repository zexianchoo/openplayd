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

## Blockers and unverified checks

- The combined daemon now uses [#2](https://github.com/zexianchoo/openplayd/issues/2). No valid LAN invocation was run. Real interface polling, scoped announcement and withdrawal on Ctrl+C still need an authorized network test.
- Linux and Windows runs are not verified locally. No UxPlay comparison, live multicast, second host or device run. [Parent task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery) and T2 remain open.

## Future manual procedure, not run

After separate authorization on a trusted test LAN, record the receiver and observer OS versions, commit, sanitized interface and commands per the [evidence template](../migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case).

1. Confirm default startup has no advertisement. Request the explicit LAN pair on one selected interface. Check for one service instance there and none on another link. Count instances, not repeated mDNS packets.
2. From another host browse and resolve `_airplay._tcp.local.`. Compare the resolved address and port with the actual listener. Send the [README probe](../../../README.md#try-it) to that endpoint and require 200, matching CSeq and only OPTIONS. Record registration, resolution and TCP outcomes separately.
3. Repeat with an occupied port and a changed interface. Expect no publication on bind failure and no migration on change. On graceful stop, record the local withdrawal request before listener close and measure peer record disappearance separately. A cached result after stop is not proof of a live registration. Check for fresh announcements and TCP reachability before classifying delay or failure.
