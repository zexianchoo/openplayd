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

#### Scenario: Idle probes at shutdown
- **WHEN** a receiver stops with admitted OPTIONS peers idle or partway through the next header, including at capacity
- **THEN** shutdown SHALL join the workers within the existing two-second budget without waiting for peer input, drain the active gauge and preserve the admission totals
- **AND** short cancellation checks SHALL neither reject a fragmented request nor renew its 15-second header deadline

T19 / 20.1 lifecycle evidence, 2026-12-29 UTC: PR #59 Windows default job 162327590746 at `1e1457e` reported `ShutdownTimeout` in the isolation and capacity tests. On macOS arm64, the synthetic no-wake check withheld socket shutdown and peer EOF. The unsliced reader missed the stop bound. With 200 ms maximum waits the Windows probe reader passed a split OPTIONS request across a 350 ms pause, then exited on cancellation alone. The public loopback test also checks two cancellation outcomes, terminal channel closure, peer EOF or reset, and final gauges. Run `cargo test --locked --offline -j1 --lib receiver::` and `cargo test --locked --offline -j1 --test telemetry`. Both passed locally (2 and 4 tests). This exercises the fallback reader on macOS, not Winsock. Windows validation remains pending.
