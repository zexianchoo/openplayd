## ADDED Requirements

### Requirement: Owned synthetic frame delivery
For each valid packet released by [the reorder window](../audio-clock-reordering/spec.md), the pipeline SHALL synchronously pass the sink one owned frame containing the original payload, sequence, generation and converted playout time. The null sink SHALL count frames and payload bytes and discard the frames without decoding or playing them.

#### Scenario: Wrap and duplicate replay
- **WHEN** the fixture sends 16-byte PCM packets 65534, 0, 65535, 0, 1 within the wait limit
- **THEN** the sink receives unchanged payloads for 65534, 65535, 0, 1 once each in the same generation at 0, 1, 2, 3 ms and counts four frames and 64 bytes

[Issue #5](https://github.com/zexianchoo/openplayd/issues/5) · [Parent task 5.2](../../../migrate-uxplay-to-rust/tasks.md#5-m4-audio) · [T4](../../../migrate-uxplay-to-rust/testing.md#t4-headless-audio)

Run these from the repository root with the [synthetic fixture](../../../../../tests/audio.rs). The test trace observes the frames passed to the null sink. No device or network is needed.

```sh
cargo test --locked --test audio reorders_across_both_wraps
cargo test --locked --test audio missing_packet_expires
cargo test --locked --test audio flush_discards
```

#### Scenario: Admission without delivery
- **WHEN** 65534 has been written and 0 is accepted while 65535 is missing
- **THEN** the sink still counts one frame until the gap is filled or expires

### Requirement: No fabricated or obsolete output
The pipeline SHALL omit missing, duplicate, late and invalidated samples from output. Flush SHALL preserve cumulative sink counts without writing pending samples.

#### Scenario: Recovery after a missed deadline
- **WHEN** 65535 is missing between 65534 and the buffered packets 0 and 1, the 10 ms deadline expires and 65535 subsequently arrives
- **THEN** the entire output is 65534, 0, 1 at 0, 2, 3 ms with neither a replacement frame nor a late write

#### Scenario: Old samples after a reset
- **WHEN** 10 has been written, 12 is buffered, a flush occurs at 1 ms, old-generation 11 arrives, fresh 1 arrives and the clock advances another 20 ms before polling
- **THEN** total output is two frames, with only fresh 1 delivered after the flush, tagged with the new generation and anchored at 1 ms
