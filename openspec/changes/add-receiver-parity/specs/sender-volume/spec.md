## ADDED Requirements

### Requirement: Native volume follows the current audio session
For enabled music, mirrored sound and direct sound, the receiver SHALL apply the authorized owner's native volume requests to that session's PCM exactly once. It SHALL support finite values from -30 through 0 dB and the -144 dB mute sentinel. It SHALL return the last applied value on a volume query, not a constant. The operator SHALL be able to set a valid initial value and an upper limit no greater than unity gain.

#### Scenario: Set, mute and restore
- **WHEN** the owner requests -6 dB, mute, then -6 dB again with a 0 dB ceiling
- **THEN** the selected output applies about 0.501 times the original amplitude, then silence, then the original attenuation, and each readback matches the applied setting
- **AND** playback time continues, the host mixer and other applications do not change and a seek or pause does not reset the level

#### Scenario: Operator limit and new sender
- **WHEN** the ceiling is -12 dB and the sender requests 0 dB
- **THEN** both gain and readback reflect -12 dB, and a new session starts at its configured initial value limited by the ceiling rather than inheriting the previous gain

### Requirement: Honest acknowledgement and isolation
The receiver SHALL acknowledge a volume change only after the audio path accepts it. The last accepted state SHALL survive invalid input. Unavailable volume control SHALL be distinct from mute or 0 dB.

#### Scenario: Invalid or stale request
- **WHEN** a volume write contains duplicate, non-finite, malformed or out-of-range values, belongs to an expired owner or targets a silent route
- **THEN** the receiver rejects the write without changing the current gain, starting an output or reporting success

#### Scenario: Output cannot apply a change
- **WHEN** an update is rejected or times out
- **THEN** the sender receives failure and a late completion cannot change another session's output

#### Scenario: Parameter availability and block boundaries
- **WHEN** a paired mirror session queries before its configured audio stream opens
- **THEN** it can read the starting level but cannot write until the audio sink has opened
- **AND** a disabled output reports unavailable, a malformed write does not end playback and each complete subsequent PCM block uses one accepted level

#### Verification
For [11.4](../../tasks.md), send paired loopback `SET_PARAMETER` and `GET_PARAMETER` requests against a known non-clipping PCM ramp and memory sink. Compare settled samples to the input times `10^(effective dB/20)` within one integer sample unit. Require silence for mute and the zero slider position, and unchanged samples at unity. Use [13.2](../../../configure-media-output/specs/session-gain-curve/spec.md) for the position mapping and ceiling. Include rapid alternating requests, an unavailable sink and two owners. Under T10, use the iPhone and Mac volume controls separately at a safe master level on each route. Verify actual attenuation, mute, readback and unchanged system volume. Record absent sender commands as unverified, not a pass.
