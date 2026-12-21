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
