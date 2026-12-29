## ADDED Requirements

### Requirement: Collect bounded in-process measurements
The receiver SHALL provide independent aggregate snapshots per metrics handle, never a global event log.

#### Scenario: Expected behavior
- **WHEN** two receivers run concurrently and one shuts down
- **THEN** only its own handle reflects its traffic; active gauges drain and totals remain readable

#### Scenario: Refusal or regression
- **WHEN** a connection exceeds capacity or a pairing fails
- **THEN** the corresponding failure count increases without a spurious active session or private label

Verification: Run `cargo test --locked --features direct --test telemetry` and paired generated media checks. Inspect positive counts, rejection, cleanup and a fixed schema.
