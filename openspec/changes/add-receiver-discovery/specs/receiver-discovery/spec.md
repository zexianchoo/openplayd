## ADDED Requirements

### Requirement: Explicit LAN opt-in
The receiver SHALL require both an advertisement flag and a specific local LAN socket address for discovery mode.

#### Scenario: Unsafe binding
- **WHEN** advertisement is requested without an address or with a wildcard address
- **THEN** startup fails before any LAN listener or registration is created

### Requirement: Accurate registration
The receiver SHALL register `_airplay._tcp.local.` only on the selected interface after binding and SHALL NOT claim unsupported media features.

#### Scenario: Second host probes the receiver
- **WHEN** a peer resolves the advertised service on the chosen LAN and sends OPTIONS to its endpoint
- **THEN** the peer receives 200 with matching CSeq and only OPTIONS advertised

#### Scenario: Bind failure
- **WHEN** the requested port is occupied
- **THEN** startup fails without publishing a service

### Requirement: Registration lifecycle
The receiver SHALL withdraw the service on graceful termination and close the listener on registration failure.

#### Scenario: Normal shutdown
- **WHEN** the receiver receives a graceful stop request
- **THEN** the registrar is instructed to remove the service before listener teardown

#### Scenario: Registration denied
- **WHEN** the backend rejects registration
- **THEN** the process exits unsuccessfully without leaving a reachable listener
