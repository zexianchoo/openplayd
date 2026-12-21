## ADDED Requirements

### Requirement: Bounded clear frame reassembly
The video queue SHALL admit ordered, contiguous fragments of a nonzero RGBA8 frame only within configured frame and byte budgets, including the complete reservation for any unfinished frame.

#### Scenario: Split frame at capacity
- **WHEN** contiguous fragments repeat the same metadata and together fill the last available reservation
- **THEN** the queue owns the bytes independently of the source, charges one frame and emits exactly one complete frame in order

#### Scenario: Invalid or excess input
- **WHEN** a fragment has an invalid offset, empty or excess data, conflicting metadata, or its frame would exceed a limit
- **THEN** the queue rejects it without emitting a partial frame, exceeding either limit or evicting an already completed frame

### Requirement: Ordered format and generation changes
Delivery SHALL announce the format with generation and timestamp before the first frame of a timeline or changed dimensions and SHALL require sync at startup, after loss or reset, and on format change.

#### Scenario: Loss and dimension change
- **WHEN** a frame is missing, incomplete or dropped at capacity, or a new dimension is requested
- **THEN** dependent frames are rejected until the next complete supported sync frame, and any older accepted frames retain their original format

#### Scenario: Reset during backpressure
- **WHEN** a reset succeeds with stalled or incomplete frames and a delayed prior-generation fragment arrives
- **THEN** pending data is discarded, that fragment is counted as late without disturbing fresh reassembly and only new-generation output follows

#### Scenario: Timestamp moves backwards
- **WHEN** a later frame has a timestamp earlier than the last complete frame in its generation
- **THEN** it is counted as late and cannot rewind presentation

#### Scenario: Headless regression check
- **WHEN** a contributor runs `cargo test --locked --test video`
- **THEN** the suite verifies exact pixel order across splits and stalls, no over-budget reservations, explicit invalid, full, late and sync errors, and no stale output. See [results](../../evidence.md).

[Issue #6](https://github.com/zexianchoo/openplayd/issues/6) · [Task 6.1](../../../migrate-uxplay-to-rust/tasks.md#6-m5-video-and-output) · [T5](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)
