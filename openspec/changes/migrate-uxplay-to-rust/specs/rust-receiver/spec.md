## ADDED Requirements

### Requirement: Separate Rust receiver core
The daemon SHALL run headless protocol tests without linking UxPlay or loading a native renderer. Capabilities SHALL reflect available providers and backends.

#### Scenario: Missing backend
- **WHEN** a required backend is unavailable
- **THEN** the receiver omits its capability and rejects the operation without reporting playback success

### Requirement: Session ownership
The receiver SHALL isolate per-session resources and serialize state transitions. Unauthorized sessions SHALL NOT allocate media sinks.

#### Scenario: Authorization denied
- **WHEN** an authorization provider denies a session
- **THEN** no media worker starts and a different session remains unaffected

#### Scenario: Simultaneous close events
- **WHEN** an EOF and a stop event arrive for the same session
- **THEN** cleanup releases each worker, socket and registry slot exactly once

### Requirement: Bounded media delivery
The receiver SHALL bound per-session queues by bytes and packet count, and invalidate pending media on flush.

#### Scenario: Delayed output after seek
- **WHEN** data from the old timeline completes after a seek commits
- **THEN** the receiver discards the obsolete data and retains the new position

#### Scenario: Slow consumer
- **WHEN** the renderer stops draining its queue
- **THEN** the queue stays within both limits and cancellation remains available

#### Scenario: Clear video discontinuity
- **WHEN** a clear frame is incomplete, lost, rejected at capacity or changes dimensions
- **THEN** only a complete sync frame may start or resume the affected stream, with a timestamped format event before the first frame of each generation or changed format

#### Scenario: Video reset under backpressure
- **WHEN** a reset succeeds while a sink is stalled
- **THEN** the sink and queue discard prior-generation data including any incomplete frame, and late fragments cannot affect the new generation

#### Scenario: Video sink failure
- **WHEN** the sink rejects a command, fails delivery or reports an asynchronous error
- **THEN** the operation reports the failure, queued data is discarded and shutdown is attempted even at capacity
