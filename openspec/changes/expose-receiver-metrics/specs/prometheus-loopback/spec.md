## ADDED Requirements

### Requirement: Expose a bounded local scraper
The receiver SHALL serve fixed-family Prometheus text only on an explicitly bound loopback socket.

#### Scenario: Expected behavior
- **WHEN** a client sends GET /metrics
- **THEN** the reply contains one newline-terminated snapshot and no sender data

#### Scenario: Refusal or regression
- **WHEN** the address is nonlocal or a request is malformed, too large, stalled or targets a different path
- **THEN** refuse the bind or request with bounded work and no reflected input

Verification: Run `cargo test --locked --lib telemetry::http`. Check both IP families where available, refusal, timeout, text format and release on drop.
