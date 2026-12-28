## ADDED Requirements

### Requirement: Reusable receiver library
The receiver SHALL expose reusable behavior through the public Rust library. The standalone executable SHALL use that library for protocol, session and media behavior. Library callers SHALL control configuration, output selection, storage and shutdown without spawning the CLI or parsing its diagnostics.

#### Scenario: Embedded and standalone use
- **WHEN** an external Rust consumer and the CLI run equivalent authorized input against equivalent configured sinks
- **THEN** both produce the same ordered media and session outcomes and release the selected resources on shutdown

#### Scenario: Import without startup
- **WHEN** a consumer creates a configuration or inspects supported features without starting a receiver
- **THEN** the library does not bind a port, advertise, access a device, create persistent state or install process-wide handlers

### Requirement: Separate Rust receiver core
The daemon SHALL run headless protocol tests without linking UxPlay or loading a native renderer. Capabilities SHALL reflect available providers and backends.

#### Scenario: Missing backend
- **WHEN** a required backend is unavailable
- **THEN** the receiver omits its capability and rejects the operation without reporting playback success

### Requirement: Session ownership
The receiver SHALL isolate per-session resources and serialize state transitions. Unauthorized sessions SHALL NOT allocate media sinks.

#### Scenario: Invalid transition
- **WHEN** a connected session requests streaming before authorization
- **THEN** the session returns an explicit error without changing state or allocating output

#### Scenario: Authorization denied
- **WHEN** an authorization provider denies a session
- **THEN** no media worker starts and a different session remains unaffected

#### Scenario: Authorization timeout or expiry
- **WHEN** a pending decision times out or an authorization grant expires
- **THEN** the session initiates cleanup once and rejects new output work

#### Scenario: Late completion after session replacement
- **WHEN** a completion from a previous generation arrives after a registry slot is reused
- **THEN** the registry ignores it without changing the replacement session's state or buffers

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

#### Scenario: Reordered audio across wrap
- **WHEN** audio arrives within the reorder window as 65534, 0, 65535, 0, 1 with a wrapping RTP timestamp
- **THEN** the sink receives 65534, 65535, 0, 1 once each with nondecreasing playout times in the same generation

#### Scenario: Audio loss at the deadline
- **WHEN** a buffered packet reaches its wait limit with an earlier sequence still missing
- **THEN** the next poll or arrival advances past the gap, counts the loss and rejects the missing packet even if it arrives exactly at the deadline

#### Scenario: Audio flush with outstanding work
- **WHEN** a flush invalidates the current generation
- **THEN** queued audio is discarded without draining, delayed old-generation input is rejected and the next generation starts with fresh sequence and time anchors

#### Scenario: Clear video discontinuity
- **WHEN** a clear frame is incomplete, lost, rejected at capacity or changes dimensions
- **THEN** only a complete sync frame may start or resume the affected stream, with a timestamped format event before the first frame of each generation or changed format

#### Scenario: Video reset under backpressure
- **WHEN** a reset succeeds while a sink is stalled
- **THEN** the sink and queue discard prior-generation data including any incomplete frame, and late fragments cannot affect the new generation

#### Scenario: Video sink failure
- **WHEN** the sink rejects a command, fails delivery or reports an asynchronous error
- **THEN** the operation reports the failure, queued data is discarded and shutdown is attempted even at capacity
