## ADDED Requirements

### Requirement: Monotonic audio timeline
The pipeline SHALL anchor the first frame of each generation to the injected monotonic clock. It SHALL convert ordered 32-bit RTP timestamp deltas at the configured tick rate, carrying fractional nanoseconds and discarding deltas of at least half the timestamp space without moving the last good anchor.

#### Scenario: Timestamp wrap
- **WHEN** the virtual clock starts at zero and ordered timestamps at 8000 Hz are 4294967280, 4294967288, 0 and 8
- **THEN** playout times are 0, 1, 2 and 3 ms despite reordered arrivals

[Issue #5](https://github.com/zexianchoo/openplayd/issues/5) · [Parent task 5.1](../../../migrate-uxplay-to-rust/tasks.md#5-m4-audio) · [T4](../../../migrate-uxplay-to-rust/testing.md#t4-headless-audio)

Run `cargo test --locked --test audio` from the repository root. For the deadline tie alone run `cargo test --locked --test audio arrival_at_deadline`.

#### Scenario: Backward timestamp between fractional ticks
- **WHEN** successive packets at 48000 Hz carry timestamps 0, 1, 0, 2 and 3 starting at virtual time zero
- **THEN** one invalid timestamp is counted and the valid playout times are 0, 20833, 41666 and 62500 ns

### Requirement: Bounded sequence window
The queue SHALL order unique packets by forward 16-bit distance from the next expected sequence, bound both packet count and payload bytes, and reject empty or oversized payloads before copying them. The maximum forward distance SHALL equal the packet limit.

#### Scenario: Full window across wrap
- **WHEN** 65533 is followed by 2, 65535, 1 and 0 with four slots and a 64-byte budget for 16-byte packets
- **THEN** the queue holds four packets and 64 bytes, rejects 3 as outside the window and 1 as a duplicate, and drains in sequence when 65534 arrives

#### Scenario: Payload budget exhausted before packet capacity
- **WHEN** one 16-byte packet is waiting and a second out-of-order 16-byte packet would exceed a 31-byte budget
- **THEN** admission returns `ByteLimit` and occupancy remains one packet and 16 bytes

#### Scenario: Unsafe configuration
- **WHEN** the clock rate, wait, packet limit or byte limit is zero, or the packet limit is at least 32768
- **THEN** construction returns `InvalidConfig` without starting a stream

### Requirement: Loss deadlines
On a poll or current-generation push, the queue SHALL expire packets that have waited at least the configured duration before admitting new input. It SHALL count holes through the furthest expired sequence, release contiguous successors and reject skipped sequences as late.

#### Scenario: Missing packet during silence
- **WHEN** 65534 and 0 arrive at time zero with a 10 ms wait and a duplicate 0 and a new 1 arrive at 9 ms
- **THEN** the duplicate does not extend the wait, only 65534 has been released at 9 ms, and polling at 10 ms releases 0 and 1 with one loss

#### Scenario: Late arrival exactly at expiry
- **WHEN** 0 and 4 arrive at zero, 2 and 6 arrive at 9 ms within a five-packet window and 1 arrives at the 10 ms deadline
- **THEN** 1 is late, 2 and 4 are released with two losses, and 6 remains buffered until 19 ms if 5 stays missing

### Requirement: Generation reset
Flush SHALL advance the generation, clear the pending queue without draining it, reset both anchors and reject all input tagged with a previous generation.

#### Scenario: Restart after flush
- **WHEN** 10 was delivered, 12 is pending and the stream is flushed at 1 ms
- **THEN** the queue is empty and a fresh packet 1 can anchor playout at 1 ms

#### Scenario: Delayed completion
- **WHEN** packet 11 arrives after flush with the previous generation tag
- **THEN** admission returns `StaleGeneration` without changing the new timeline
