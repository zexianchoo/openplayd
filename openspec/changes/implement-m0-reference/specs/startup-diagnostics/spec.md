## ADDED Requirements

### Requirement: Immutable loopback startup
The daemon SHALL parse its configuration once, accept only an optional `--port N` of one to five ASCII decimal digits in the range 0 to 65535 and bind a single IPv4 loopback TCP listener. It SHALL select the OPTIONS-only probe, admit at most 32 concurrent connections and publish no discovery records.

#### Scenario: No arguments on a free default port
- **WHEN** openplayd starts without arguments and can bind `127.0.0.1:7000`
- **THEN** it reports that address after bind and a local OPTIONS probe receives 200 with its original CSeq and `Public: OPTIONS`
- **AND** it opens no additional network listener and performs no LAN registration

#### Scenario: Explicit port selection
- **WHEN** the daemon starts with `--port 0` or a free nonzero port
- **THEN** it reports the actual OS-assigned or selected nonzero port on `127.0.0.1` without enabling another capability

#### Scenario: Invalid configuration
- **WHEN** the port value is missing, malformed, out of range or specified twice, or an unsupported option is supplied
- **THEN** it exits 1 before binding, writes only `openplayd: usage: openplayd [--port PORT]` to stderr and leaves stdout empty

### Requirement: Safe diagnostics and restart
The daemon SHALL report only fixed event descriptions and the bound local address on stderr. It SHALL NOT echo raw arguments, sender fields or OS error text. A failed bind SHALL exit nonzero without selecting a fallback address.

#### Scenario: Occupied port
- **WHEN** a second instance attempts to bind the same occupied loopback endpoint
- **THEN** it exits 1 with only `openplayd: port in use` on stderr and the original probe still answers

#### Scenario: Stop and restart with synthetic input
- **WHEN** the owner terminates the probe after a request containing a synthetic marker, waits for exit and starts a replacement on the same port
- **THEN** the replacement binds and answers the same request with the same status, CSeq and headers
- **AND** neither process emits the marker or any diagnostics beyond its startup message

#### Scenario: Verify both local startup modes
- **WHEN** the following commands exercise both port modes on a host where the default bind succeeds
- **THEN** both replays match and the no-argument child exposes only the expected loopback listener

[Issue #1](https://github.com/zexianchoo/openplayd/issues/1) · [Parent 1.3](../../../migrate-uxplay-to-rust/tasks.md#1-m0-reference-and-configuration) · [T0](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

```sh
cargo test --locked --bin openplayd
cargo build --locked
python3 scripts/compare_m0.py
python3 scripts/compare_m0.py --default-port
```

Expect passing argument tests and two specification-only matches. If an unrelated process prevents startup on 7000, record the default case as blocked and leave that process alone. For local socket evidence on macOS, inspect only the owned no-argument child's PID with `lsof -nP -a -p <child-pid> -i`. Expect one TCP listener on `127.0.0.1:7000` and no UDP sockets. Confirm no registrar in `src/main.rs` without browsing the LAN.
