## ADDED Requirements

### Requirement: Scale session gain once
The receiver SHALL extend [M10 sender volume](../../../add-receiver-parity/specs/sender-volume/spec.md) with finite initial fraction `-vol` from 0 to 1 (default 1), range `-db low[:high]` (default -30:0, omitted high 0, low negative and below high) and optional `-taper`.

#### Scenario: Independent settings
- **WHEN** the operator omits the upper gain
- **THEN** the range ends at 0 dB before the session ceiling

### Requirement: Map the sender position to gain
Initial zero SHALL mean -144 dB mute. Other initial fractions map linearly from -30 to 0 sender dB. For sender levels in that interval, fraction f is (level + 30) / 30. Zero fraction and mute SHALL produce silence. For positive f the flat gain in dB interpolates low to high. Taper SHALL take the greater of flat gain and high + 10 log₂(f). Apply the M10 ceiling last and distinguish sender position from effective gain.

#### Scenario: Start and change level
- **WHEN** a new session starts at 0.5 with default range and taper
- **THEN** its initial sender level is -15 dB, effective gain is -10 dB and mute yields zero samples without changing the host mixer

#### Scenario: Positive endpoint cannot boost the output
- **WHEN** the operator chooses -40:6 and the sender selects full position
- **THEN** readback and output are limited to the configured ceiling, at most 0 dB
- **AND** the public sender position remains available independently of the effective level

#### Scenario: Invalid range
- **WHEN** low equals high, a level is nonfinite or initial fraction exceeds one
- **THEN** reject the settings without changing an active session

**T12 procedure**

- Offline: use a constant 10000-count PCM fixture on music, mirror and direct routes. At half position expect 1778 flat or 3162 tapered within one count. Repeat flat at -40:0 for 1000. Check exact mute, unity, a -12 dB ceiling and reset on reconnect.
- Reference: compare initial readback and measured gains at zero, quarter, half and full on pinned UxPlay. Record positive boost limited by M10 separately.
- Device: repeat the sweep, mute and reconnect with each sender. Verify applied levels, owner readback and unchanged system volume.
