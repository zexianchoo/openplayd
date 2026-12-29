## ADDED Requirements

### Requirement: Bind metrics to the receiver lifetime
The receiver SHALL start HTTP only with an explicit `--metrics IP:PORT` prefix on a supported receiver command.

#### Scenario: Expected behavior
- **WHEN** the receiver runs, handles RTSP and stops
- **THEN** scrapes show changing values and both ports become reusable

#### Scenario: Refusal or regression
- **WHEN** a port is busy or an invocation is invalid
- **THEN** startup fails without an orphan listener or secret-bearing diagnostic

Verification: Run `cargo test --locked --test metrics_cli` with ephemeral loopback ports, default startup, invalid options, real OPTIONS and shutdown.
