## ADDED Requirements

### Requirement: Segmentation-independent RTSP dispatch
The probe SHALL separate request parsing, method dispatch and response encoding. Deterministic replay and loopback TCP SHALL use the same connection loop and produce identical response bytes for the same bodyless RTSP/1.0 requests regardless of chunk boundaries.

#### Scenario: Replay one or two OPTIONS probes
- **WHEN** a probe with CSeq `01`, alone or followed by one with CSeq `4294967295`, arrives whole, split at each possible byte boundary or byte by byte
- **THEN** each probe receives one ordered 200 with its original CSeq digits, `Public: OPTIONS` and `Content-Length: 0`

#### Scenario: Unsupported method keeps the pipeline open
- **WHEN** a valid bodyless PLAY precedes OPTIONS
- **THEN** the probe returns 501 then 200, each with the corresponding CSeq, only OPTIONS advertised and zero content length

#### Scenario: Invalid input ends dispatch
- **WHEN** a complete header with duplicate CSeq or Content-Length fields, CSeq `4294967296`, a nonzero body length or HTTP/1.1 precedes a valid probe
- **THEN** the loop sends one bodyless 400 and closes without dispatching the buffered probe

#### Scenario: Incomplete input never reaches dispatch
- **WHEN** EOF interrupts a header or 16,384 bytes arrive without its terminator
- **THEN** the loop stops without replying to that header or processing trailing bytes

#### Verification

[Issue #2](https://github.com/zexianchoo/openplayd/issues/2) · [Task 2.2](../../../migrate-uxplay-to-rust/tasks.md#2-m1-transport) · [T1 acceptance matrix](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Source-only review](../../../migrate-uxplay-to-rust/m1-transport.md#source-review-not-differential-replay)

- Synthetic replay: `cargo test --locked --lib transport::replay`
- Loopback TCP: `cargo test --locked --test control`
