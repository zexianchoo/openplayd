## ADDED Requirements

### Requirement: Shared clear A/V playout
One session-owned pipeline SHALL use one monotonic clock and generation for ordered M4 audio and M5 video. It SHALL bound pending payloads per stream, suspend both presentations during pause and discard both queues on flush or shutdown.

#### Scenario: Paired deadline
- **WHEN** the owner polls with one due tone and one due flash after a pause
- **THEN** both sinks accept the due samples without counting paused time towards playout and no future sample is submitted early

#### Scenario: Reset or terminal sink error with pending media
- **WHEN** a reset succeeds or a terminal sink failure occurs with pending media
- **THEN** neither old stream can reach output, and only a successful reset permits fresh input at the next generation

Run `cargo test --locked --test av -- --nocapture` and repeat with `--features gstreamer` before `--test`. Inspect paired marker differences, missed pairs, saturation, loss recovery and stopped sinks separately from device output.

### Requirement: Acknowledged video output
The owner SHALL support a headless sink without native dependencies, make native rendering opt-in and distinguish successful submission, backpressure and sink failure.

#### Scenario: Pause and resume
- **WHEN** a sink acknowledges pause and later resume
- **THEN** no frame is submitted during pause and subsequent delivery preserves the pending order and PTS

#### Scenario: Renderer stalls
- **WHEN** a sink reports backpressure
- **THEN** one pump returns stalled without consuming or duplicating the head, queue limits hold and shutdown remains possible without another data write

#### Scenario: Sink command or bus failure
- **WHEN** a command fails, a frame cannot be submitted or a pump observes a native bus error even while idle
- **THEN** the error surfaces, no further frames are admitted, pending data is discarded and sink shutdown is attempted even at capacity

#### Scenario: Native reset and disconnect
- **WHEN** the optional native sink resets with pending data and then receives new color bars
- **THEN** only fresh pixels with the correct dimensions and PTS emerge after reset, and disconnect returns the pipeline to NULL

### Requirement: Distinct T5 evidence
The test report SHALL distinguish simulated markers, native headless video, paired A/V scheduling and physical output, and SHALL NOT use synthetic timing to claim integrated T5 acceptance.

#### Scenario: Clean integrated run
- **WHEN** a paired sink presents synchronized flashes and tones once per second for 30 minutes after 10 seconds of warm-up
- **THEN** the clean run requires all 1,800 pairs and a p95 absolute sink presentation difference no greater than 80 ms, not an arrival-time comparison

#### Scenario: Missing markers or unavailable dependencies
- **WHEN** a clean marker is missing or a required clock, audio sink or real backend is unavailable
- **THEN** count misses separately, mark the integrated result failed or blocked as applicable and leave the gate open

#### Scenario: Headless regression check
- **WHEN** a contributor runs `cargo test --locked --test video --test t5 -- --nocapture`
- **THEN** the suite verifies ordered pause/resume, surfaced failures, zero clean misses and separate jitter, loss and two-second interruption results.

#### Scenario: Paired native loss and interruption
- **WHEN** both native sinks receive 1,800 virtual slots with seed 42, up to 60 ms jitter, 18 isolated losses and a separate two-slot gap
- **THEN** 1,780 matching pairs reach the two sinks, the first surviving audio marker after each gap is released within the 10 ms reorder wait from arrival and both pipelines stop with empty queues

#### Scenario: Optional native verification
- **WHEN** a contributor runs `cargo test --locked --features gstreamer --test gstreamer -- --nocapture`
- **THEN** the suite verifies correct headless samples and NULL after close, including stalled shutdown within two seconds.

After #5, repeat the paired marker procedure above through null and real sinks. Change dimensions, pause, drop frames, stall and disconnect. Record presentation differences, misses, recovery, per-enqueue occupancy and zero session workers and owned sockets within two seconds. Record physical output separately. See [blockers](../../evidence.md).

[Issue #6](https://github.com/zexianchoo/openplayd/issues/6) · [Task 6.2](../../../migrate-uxplay-to-rust/tasks.md#6-m5-video-and-output) · [T5](../../../migrate-uxplay-to-rust/testing.md#measurement-and-device-runs)
