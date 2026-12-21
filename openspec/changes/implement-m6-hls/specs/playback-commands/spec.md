## ADDED Requirements

### Requirement: Only the latest valid seek commits
The controller SHALL distinguish starting a seek from applying it. Only a successful output acknowledgement for the current request SHALL commit the requested position. A seek outside the selected playlist SHALL return `OutOfRange` without replacing an active request.

#### Scenario: Superseded seek
- **WHEN** a delayed read at zero is superseded by a seek to 1,750 ms in the French fixture
- **THEN** only the new segment reaches output, with offset 250 ms, and the position becomes 1,750 ms only after acknowledgement
- **AND** a late result for the first request returns `Stale` without changing the snapshot

#### Scenario: Seek beyond the timeline
- **WHEN** the owner seeks to the exact end of a four-second playlist during a valid read
- **THEN** the controller returns `OutOfRange` and the original read can still commit

#### Scenario: Rejected seek
- **WHEN** the segment is available but output rejects the seek
- **THEN** the controller returns `Output` and keeps the last acknowledged position

### Requirement: Acknowledged rate and terminal stop
The controller SHALL report only acknowledged rates and stop state. Stop SHALL close admission and cancel outstanding work before applying the output command. An acknowledged stop SHALL be idempotent.

#### Scenario: Rate change and refusal
- **WHEN** output accepts normal speed and then rejects pause
- **THEN** the first change is reflected in the snapshot, the second returns `Output` and the rate remains normal

#### Scenario: Stop during retry
- **WHEN** output accepts stop while a missing segment is being retried and a duplicate stop follows
- **THEN** the source closes the read, output stops once and the snapshot reports stopped with paused rate
- **AND** late failures and new seeks issue no further requests

#### Scenario: Stop refusal
- **WHEN** output rejects stop
- **THEN** the last acknowledged snapshot remains unchanged and new seeks and rate changes return `Stopped`
- **AND** a subsequent successful stop updates the snapshot without reopening admission

### Requirement: Registry generation and shutdown
Each valid streaming seek SHALL flush the M3 generation before dispatch. Completion SHALL require both the live streaming ticket and the active attempt ID. Registry shutdown SHALL report output failure without skipping other owners or implicitly retrying a refused stop.

#### Scenario: Seek invalidates prior generation
- **WHEN** a second valid seek supersedes an outstanding read
- **THEN** the old socket closes and only the new ticket paired with the new request can commit the segment

#### Scenario: One output rejects shutdown
- **WHEN** two sessions have active reads and the first output rejects stop
- **THEN** both reads close, both sessions are removed and shutdown reports the refusal after attempting each output once

**Verification**

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) · [Parent task 7.2](../../../migrate-uxplay-to-rust/tasks.md#7-m6-hls) · [T6](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

Run `cargo test --locked --test hls`. Expect the fake output and snapshots to agree on applied commands, with no stale commits or post-stop requests. See [evidence](../../evidence.md).
