## ADDED Requirements

### Requirement: Offline opt-in and interface gate
The [task 3.1](../../../migrate-uxplay-to-rust/tasks.md#3-m2-discovery) suite SHALL test discovery selection without consulting live interfaces, publishing multicast or binding outside loopback.

Run `cargo test --locked --features discovery --lib discovery::` for synthetic cases and `cargo test --locked --test control` for the existing loopback wire contract. See [evidence and blockers](../../evidence.md) for platform commands, observed results and the separate manual gate.

#### Scenario: Local default
- **WHEN** neither LAN option is supplied
- **THEN** discovery returns no listener or registration and leaves the ordinary loopback path in control

#### Scenario: Specific interface selected
- **WHEN** both options identify one active local unicast address in the synthetic inventory
- **THEN** selection returns its nonzero interface index and respects any numeric IPv6 scope

#### Scenario: Unsafe or ambiguous selection
- **WHEN** either option is missing or an address is wildcard, loopback, multicast, broadcast, IPv4-mapped, unscoped link-local IPv6, nonlocal or ambiguous
- **THEN** the request fails before a LAN bind or registration attempt

### Requirement: Scoped registration evidence
The [T2](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix) harness SHALL distinguish the bound TCP endpoint, the service record, the backend acknowledgement and the peer's observations.

#### Scenario: Bound probe
- **WHEN** the loopback fixture requests port zero and the fake registrar accepts
- **THEN** it observes exactly one already-bound endpoint with the assigned port and selected index, and an OPTIONS exchange preserves CSeq and advertises only OPTIONS
- **AND** offline record construction for IPv4 and IPv6 yields only that address and port, the matching family and index, and no media claims

#### Scenario: Occupied port or registration denied
- **WHEN** the listener port is occupied or the interface changes before registration
- **THEN** the registrar receives no request
- **WHEN** the registrar rejects a bound endpoint
- **THEN** startup reports failure and the same port is available again

#### Scenario: No matching backend acknowledgement
- **WHEN** the selected multicast membership is absent, an error or name conflict occurs during startup, or the deadline expires without a matching announcement
- **THEN** startup fails, cleans up any pending registration and closes the listener rather than claiming peer visibility or trying another interface

### Requirement: Lifetime and withdrawal evidence
The listener owner SHALL request withdrawal at most once per registration and before releasing TCP on stop or loss of the selected interface.

#### Scenario: Graceful stop
- **WHEN** a client disconnects and the listener later receives repeated stop requests
- **THEN** client EOF leaves registration intact and the registrar observes exactly one withdrawal while the port is still bound

#### Scenario: Interface change or cleanup failure
- **WHEN** the selected address disappears, its index changes, or interface enumeration fails after publication
- **THEN** the owner requests withdrawal and stops accepting without republishing elsewhere
- **AND** a failed withdrawal returns an error but does not keep the listener open

### Requirement: Separate second-host evidence
[Issue #3](https://github.com/zexianchoo/openplayd/issues/3) SHALL remain pending until the [discovery checklist](../../../add-receiver-discovery/tasks.md) has platform and second-host evidence independent of the fake registrar.

#### Scenario: Trusted LAN acceptance
- **WHEN** an authorized second host browses and resolves the integrated receiver, probes it, and observes shutdown
- **THEN** the evidence records both OS versions, sanitized interface and endpoint, one service on the selected link only, the OPTIONS result, and withdrawal timing separately from cache expiry

#### Scenario: Missing or inconclusive run
- **WHEN** the platform matrix or second host is unavailable, discovery fails, or only cached data is observed
- **THEN** report the missing or failed step separately from local acknowledgement and TCP reachability, and do not mark T2 complete
