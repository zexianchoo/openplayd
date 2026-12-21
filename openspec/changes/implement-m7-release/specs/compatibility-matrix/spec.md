## ADDED Requirements

### Requirement: Real-time headless observation
The optional GStreamer soak SHALL measure 1,800 consecutive one-second slots after ten warm-up slots and distinguish headless sink delivery from physical device output.

#### Scenario: A scheduled marker is absent
- **WHEN** the clock misses a whole slot, a callback fails to arrive or the paired timestamps differ
- **THEN** the test fails rather than dropping the slot from the p95 calculation

#### Scenario: Complete run
- **WHEN** both headless sinks observe all markers
- **THEN** absolute callback-time difference p95 is at most 80 ms, every enqueue fits the queue limits and both pipelines return to NULL in under two seconds

### Requirement: Repeatable loopback preflight
The [#8](https://github.com/zexianchoo/openplayd/issues/8) [task 8.1](../../../migrate-uxplay-to-rust/tasks.md#8-m7-release) preflight SHALL exercise 100 consecutive connections on an ephemeral loopback listener using synthetic OPTIONS requests. It SHALL report test-process RSS every ten cycles or mark the sample unavailable. It SHALL NOT count a connection as a receiver session.

#### Scenario: Local verification
- **WHEN** `cargo test --locked --test soak -- --nocapture --test-threads=1` runs from the repository root
- **THEN** all 100 probe cycles pass, injected disconnect and cleanup errors are detected, and synthetic timing checks reject missing markers and excessive p95 without claiming playback

#### Scenario: Clean connection cycle
- **WHEN** the probe returns two ordered, exact responses with the requested CSeq values and the client half-closes
- **THEN** the cycle counts only after EOF and a successful worker join within two seconds

#### Scenario: Failed connection cycle
- **WHEN** a reply differs, the peer disconnects early, the worker panics or returns an error, or teardown times out
- **THEN** the preflight fails and identifies the cycle even if an earlier reply succeeded

### Requirement: Integrated session soak
The [T7](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix) report SHALL distinguish integrated connect/stop cycles from probe tests, sample daemon RSS every ten cycles and record queue bytes and packet counts against both configured limits at every enqueue.

#### Scenario: Complete teardown
- **WHEN** all 100 integrated cycles finish without panic, deadlock or unexpected disconnect, respect both queue limits and release every session slot, worker and owned socket within two seconds of each stop
- **THEN** the report records a successful lifecycle run with the teardown measurements and flags upward memory drift for investigation before promotion

#### Scenario: Leak or resource violation
- **WHEN** a session slot remains occupied, a worker or socket survives the deadline, a queue exceeds either limit, or a panic, deadlock or unexpected disconnect occurs
- **THEN** the run fails and the report identifies the first failing cycle and observation

#### Scenario: Fault recovery
- **WHEN** the [measurement procedure](../../../migrate-uxplay-to-rust/testing.md#measurement-and-device-runs) repeats with fixed seeds for jitter, 1% loss and a two-second interruption
- **THEN** the report records recovery times, drops and final states separately from clean timing and fails any run with a crash, infinite retry or unbounded queue

### Requirement: Clear A/V synchronization
The clean-run calculation SHALL pair flash and tone by scheduled marker ID on the sink presentation clock. It SHALL skip ten warm-up seconds, score one pair per second for the next 30 minutes and report missing pairs separately from nearest-rank p95 absolute skew.

#### Scenario: Complete measurement window
- **WHEN** all 1,800 measured pairs are present with p95 at or below 80 ms
- **THEN** the clean timing criterion passes for that sink only, without implying physical device output was measured

#### Scenario: Incomplete or late measurements
- **WHEN** a scheduled pair is absent or incomplete, the run ends early, or p95 exceeds 80 ms
- **THEN** the clean criterion fails even if the remaining pairs appear synchronized, and an empty sample has no p95

### Requirement: Per-feature sender evidence
The matrix SHALL separate simulated, pinned-reference and physical results. For each receiver OS/architecture and backend/plugin version it SHALL distinguish iPhone/iOS and Mac/macOS sender models and versions. It SHALL track discovery, authorization, audio, mirroring, pause/resume, stop, reconnect and supported HLS independently.

#### Scenario: Supported combination
- **WHEN** a feature has passing applicable gates and reviewed physical evidence for an exact combination
- **THEN** only that cell may claim support and it links the sanitized [case record](../../../migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case)

#### Scenario: No physical coverage
- **WHEN** a combination is unavailable or only simulated or reference results exist
- **THEN** unavailable features are `blocked`, available but untested physical cells are `not-run`, and neither implies support. Protected playback remains blocked.
