## ADDED Requirements

### Requirement: Publish only reachable receiver services (12.3)

On explicit discovery the library SHALL register `_raop._tcp` as compact hexadecimal device ID plus `@` and receiver name, and `_airplay._tcp` as receiver name. Both use the actual shared control port and consistent identity, capability and access TXT fields. Withdraw owned registrations on stop or provider loss. Default loopback startup SHALL publish nothing.

#### Scenario: Normal registration

- **WHEN** the listener binds a dynamic port and both registrations succeed
- **THEN** both records resolve to that port and neither advertises disabled features.

#### Scenario: Partial registration without an alternative

- **WHEN** either registration fails without BLE enabled
- **THEN** report discovery failure, withdraw any successful registration and stop the affected receiver.

### Requirement: Support an external Bluetooth LE beacon

With `-ble [file]` the CLI SHALL supply a beacon handoff at the chosen path or `~/.uxplay.ble`. Write the bound port (native 16-bit), PID (native 32-bit) and process invocation name bytes without a terminator. Attempt DNS-SD even in this mode. Remove only the instance's own handoff on stop or startup rollback. File creation alone SHALL NOT count as beacon reception.

#### Scenario: DNS-SD unavailable

- **WHEN** beacon handoff succeeds but DNS-SD registration fails
- **THEN** keep the receiver available for beacon discovery and report the missing DNS-SD service.

#### Scenario: Handoff fails

- **WHEN** the requested handoff cannot be written safely and completely
- **THEN** fail startup without leaving a partial handoff or active registration.

#### T11 verification

- Offline: use a fake registrar and temporary file, never multicast or radio. Check two matching records, then zero after stop. Fail each registration separately with and without BLE. Decode exactly six header bytes plus the name, simulate write failure and verify zero owned files after teardown.
- Reference: compare service labels, ports, TXT fields, handoff layout and fallback against v1.73.7, separately from sender checks.
- Device: browse and connect normally, then isolate DNS-SD and repeat with an independent BLE advertiser using the handoff. Confirm withdrawal for each route after stop. Record unsupported sender paths separately.
