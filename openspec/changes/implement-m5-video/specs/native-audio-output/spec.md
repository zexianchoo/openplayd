## ADDED Requirements

### Requirement: Bounded native PCM output
The optional GStreamer audio adapter SHALL submit timestamped interleaved S16LE mono or stereo to a trusted caller-supplied sink without automatic device selection. The single producer SHALL check appsrc byte and buffer limits before nonblocking writes.

#### Scenario: Paired delivery
- **WHEN** an authorized receiver polls with due PCM and video
- **THEN** both sinks receive their expected bytes and generation-relative PTS, with audio rate, channels and duration matching the PCM samples

#### Scenario: Backpressure
- **WHEN** the next PCM buffer cannot fit in appsrc
- **THEN** the owner reports a stall, retains the due frame within the existing media budget and retries in order without reporting premature acceptance

### Requirement: Paired lifecycle and failure handling
The media and session owners SHALL coordinate pause, resume, generation reset and stop across both outputs and surface native failures without changing the M4 synchronous sink API.

#### Scenario: Flush while paused
- **WHEN** the authorized receiver flushes during pause and later resumes
- **THEN** both pipelines discard pending media, remain paused until resume and deliver only new generation data

#### Scenario: Native failure
- **WHEN** a PCM frame is invalid, a command fails or either bus reports a terminal error during polling
- **THEN** the receiver reports a media error and attempts to stop both pipelines even when paused or backpressured

#### Scenario: Headless verification
- **WHEN** `cargo test --locked --features gstreamer --test gstreamer` runs with the SDK and base plugins
- **THEN** paired appsink tests verify PTS, payloads, pressure, pause, flush, failure and NULL teardown without a device

[Issue #6](https://github.com/zexianchoo/openplayd/issues/6) · [6.3 tasks](../../tasks.md) · [T5](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Evidence](../../evidence.md)
