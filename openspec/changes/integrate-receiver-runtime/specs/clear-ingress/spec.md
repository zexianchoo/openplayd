## ADDED Requirements

### Requirement: Explicit clear stream receiver
The receiver SHALL restrict clear publication to loopback, one client at a time, one track per client and a matching local output type. It SHALL enforce a 4096-byte ANNOUNCE limit and reject ambiguous framing before reading a body.

#### Scenario: Normal publication
- **WHEN** a local publisher negotiates the selected format with ANNOUNCE, SETUP and RECORD and sends interleaved RTP
- **THEN** the receiver emits the corresponding clear elementary stream to stdout and closes the session after TEARDOWN or EOF

#### Scenario: Invalid sequence
- **WHEN** media arrives before RECORD or the stream type does not match the selected profile
- **THEN** no payload is emitted and the receiver closes the invalid connection

### Requirement: Gap and end-of-stream handling
The receiver SHALL drive audio expiry while idle, bound every control or media frame by its original deadline, drain valid queued PCM on clean EOF or TEARDOWN and reject truncated H.264 without emitting a partial NAL. Verify with `cargo test --locked --test ingress`.

#### Scenario: A packet never arrives
- **WHEN** samples 1 and 3 arrive but 2 is missing
- **THEN** both valid samples are emitted in order after the 40 ms reorder interval or on earlier end of input, without waiting for another packet, and sink errors fail the receiver

#### Scenario: Incomplete fragmented H.264
- **WHEN** a FU-A start is followed by TEARDOWN or EOF without its end
- **THEN** the capture fails and any TEARDOWN response reports an error

#### Scenario: Final reply to a departing publisher
- **WHEN** the output writer accepts a complete TEARDOWN reply and then closes
- **THEN** the receiver submits the bounded reply as one buffer rather than separate formatting fragments
- **AND** if a short write is followed by an error, the error still fails the publication

Run `cargo test --locked --lib teardown_submits_a_complete_reply` and `cargo test --locked --test ingress`. This controls the application's writes, not TCP packetization. See the [M15 paired observations](../../../qualify-receiver-e2e/specs/public-receiver-lifecycle/spec.md#paired-functional-observations-2026-12-28).
