## ADDED Requirements

### Requirement: Isolate named receivers and port plans (12.2)

Each library instance SHALL use a UTF-8 base name (`-n`, reference default `UxPlay`) plus `@hostname` unless `-nh` suppresses it. Use an interface MAC when available, otherwise a random locally administered unicast ID. Bare `-m` requests random identity and `-m` with six colon-separated hex octets supplies the device ID. Keep it consistent across discovery and control for the instance lifetime.

#### Scenario: Random identity

- **WHEN** bare `-m` is requested with an available interface
- **THEN** the instance uses a generated ID rather than copying the interface address.

### Requirement: Name the native AirPlay receiver

The native receiver SHALL accept one explicit display name through the Rust API or `--name NAME` after the mode and optional `--persistent`, before `--bind`. This is an exact label without a hostname suffix; it does not change the separate `--receiver` policy. The default remains `openplayd`. Keep the model, trust keys, IDs and readiness line unchanged.

#### Scenario: Validate a single label before startup

- **WHEN** a label is outside 1–63 UTF-8 bytes, contains control characters, has surrounding whitespace or starts with a hyphen, or the option is duplicated or misplaced
- **THEN** reject it before binding; allow internal spaces.

#### Scenario: Custom name across discovery and pairing

- **WHEN** a native, mirror, direct or music receiver selects a name with spaces
- **THEN** the DNS-SD instance and plaintext and encrypted `/info` carry that exact name, even with restored trust. A separate valid host label identifies the endpoint. Registration conflicts still fail startup rather than renaming the receiver.

#### Scenario: Verify on a trusted LAN

- **WHEN** a named receiver starts, restarts with saved trust, and faces a second advertiser using the same name
- **THEN** check the picker and resolved service from another device, reconnect, verify the second startup fails and confirm withdrawal after shutdown. Record physical results separately from offline record and loopback tests.

### Requirement: Resolve port plans

The library SHALL support dynamic ports by default. Bare `-p` selects TCP 7100,7000,7001 and UDP 7011,6001,6000 in parser order. Accept one to three comma-separated ports for both transports or only the named `tcp` or `udp` transport. Fill missing slots consecutively after the last value. Require distinct ports within each triple in 1024–65535.

#### Scenario: Transport assignment

- **WHEN** applying explicit triples
- **THEN** in [reference slot order](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/lib/raop.c), TCP uses mirror data then shared control, not a separate third listener. UDP uses timing, control then data.

#### Scenario: Concurrent receivers

- **WHEN** two instances start with different names, IDs and disjoint port plans
- **THEN** each exposes its own endpoints and stopping either leaves the other reachable.

#### Scenario: Invalid or conflicting settings

- **WHEN** a name or ID is malformed, a range overflows, a required port is occupied or discovery reports a collision
- **THEN** reject the affected startup without silently substituting identity or ports, leaking bindings or disrupting an existing receiver.

#### T11 verification

- Offline: inject host, interface, randomness and a fake binder. Check default, suppressed suffix, fixed and generated IDs. Apply `-p 8000 -p udp 9000,9010` and expect TCP 8000,8001,8002 and UDP 9000,9010,9011. Reject `-p 65534`. Run two instances and force a third bind conflict. Expect two survivors, then zero bindings after stop.
- Reference: compare names, ID selection, legacy, dynamic and explicit port roles and collision outcomes on v1.73.7.
- Device: select each concurrent receiver independently, stop one and reconnect to the other without cross-routing.
