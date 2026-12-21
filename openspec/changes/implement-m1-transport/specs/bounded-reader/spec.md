## ADDED Requirements

### Requirement: Checked wire fields
The wire reader SHALL take bytes from a borrowed slice and decode unsigned 16-bit and 32-bit integers in network order. It SHALL advance only on success.

#### Scenario: Sequential fields fit exactly
- **WHEN** the reader consumes a u16 and a u32 from `81 02 03 04 05 06` in hexadecimal
- **THEN** it returns `0x8102` followed by `0x03040506` and a zero-length read still succeeds

#### Scenario: Requested width exceeds the remaining slice
- **WHEN** a caller requests four bytes or `usize::MAX` bytes with only three available
- **THEN** the reader returns `Truncated` without consuming any of the three bytes

### Requirement: Incremental bodyless framing
The connection loop SHALL accept an injectable chunk reader, count the final CRLF CRLF within a 16,384-byte header budget, and preserve read-ahead for the next header. TCP reads SHALL share one 15-second budget per header, not a fresh budget per chunk.

#### Scenario: Exact boundary with a following request
- **WHEN** a valid bodyless OPTIONS header ends at byte 16,383 or 16,384 and another valid probe follows, including when chunks split the terminator
- **THEN** both complete frames are dispatched in order with a fresh budget for the second header

#### Scenario: Unterminated header reaches the cap
- **WHEN** 16,384 bytes have been consumed without a complete terminator
- **THEN** the loop stops without another read or reply, even if the terminator would finish at byte 16,385 or another probe follows

#### Scenario: EOF or timeout during a header
- **WHEN** the reader reaches EOF halfway through a probe or reports a timeout before the header completes
- **THEN** the incomplete header is never dispatched and any earlier completed response remains intact

#### Verification

[Issue #2](https://github.com/zexianchoo/openplayd/issues/2) · [Parent task 2.1](../../../migrate-uxplay-to-rust/tasks.md#2-m1-transport) · [T1](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

```sh
cargo test --locked --lib wire::
cargo test --locked --lib transport::replay::header_budget
cargo test --locked --lib transport::replay::budget_exhaustion
cargo test --locked --lib transport::replay::eof_at_any
```
