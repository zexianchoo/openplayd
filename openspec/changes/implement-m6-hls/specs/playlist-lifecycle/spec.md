## ADDED Requirements

### Requirement: Session-local playlist selection
Each controller SHALL own one to eight distinct language-labelled fixture playlists. It SHALL select the first track initially, compare labels without ASCII case distinctions, and preserve the selected label on replacement. A failed edit SHALL leave the current store and active request intact.

#### Scenario: Preserve French across replacement
- **WHEN** one controller selects French and replaces its playlists with English first and an updated French track
- **THEN** it cancels its prior read and resolves the next seek against the new French track without changing another controller's selection

#### Scenario: Unknown or missing selection
- **WHEN** a language is unknown or a replacement omits the active language
- **THEN** the controller returns `UnknownLanguage` and the previously active read can still complete

#### Scenario: Invalid or oversized playlist
- **WHEN** a track exceeds 64 KiB or 512 segments, includes a nonlocal URI or unsupported tag, or has an invalid duration
- **THEN** parsing rejects the candidate before any segment request starts

### Requirement: Bounded cancellable segment requests
A controller SHALL permit at most one active segment request, with a fresh identity per attempt. It SHALL synchronously cancel superseded work, ignore stale or foreign completions and cap a read at 1 MiB. Only missing or timed-out reads SHALL be retried, for at most three total attempts.

#### Scenario: Cancel during retry
- **WHEN** a timeout triggers a second attempt and the owner cancels it
- **THEN** the source releases the read and late success or failure events neither reach output nor trigger more requests

#### Scenario: Exhaustion or invalid bytes
- **WHEN** the third attempt fails with a missing segment or timeout
- **THEN** the controller reports `Exhausted` with the last cause, without changing position or issuing a fourth attempt

#### Scenario: Invalid size
- **WHEN** a read is empty or exceeds 1 MiB
- **THEN** the controller returns `InvalidSegment` without retry or output delivery

### Requirement: Registry-scoped fixture ownership
The playback owner SHALL construct a controller only after M3 grants access and accepts Start. Expiry and stop SHALL cancel the owner's reader before stopping its output and releasing the registry slot.

#### Scenario: Denied or pending policy
- **WHEN** Start is requested before a grant or after denial
- **THEN** the controller factory is not called and no read starts

#### Scenario: Expiry and reuse
- **WHEN** a grant expires during a read and a new session reuses its connection key
- **THEN** the old reader closes, its late completion is stale and another authorized session can still commit its own read

**Verification**

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) · [Parent task 7.1](../../../migrate-uxplay-to-rust/tasks.md#7-m6-hls) · [T6](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

Run `cargo test --locked --lib playback::` and `cargo test --locked --test hls`. Expect all parser and loopback assertions above to pass with synthetic inputs only. See [evidence](../../evidence.md).
