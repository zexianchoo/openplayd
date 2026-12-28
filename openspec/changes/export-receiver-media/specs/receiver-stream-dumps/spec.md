## ADDED Requirements

### Requirement: Independent bounded elementary dumps
The library and standalone CLI SHALL independently opt into raw audio (`-admp`) and video (`-vdmp`) with optional positive count and base name, subject to [shared limits](../../design.md#shared-t14-contract) even without a count.

#### Scenario: Rotation on stream boundaries
- **WHEN** audio changes format or counted H.264 video receives a new SPS/PPS group
- **THEN** start the next numbered file from index one, using `audiodump` with `aac`, `alac` or unknown `aud` suffix and `videodump` with `h264` suffix unless a different base is selected. Uncounted H.264 uses one unnumbered file.

#### Scenario: Count or storage exhausted
- **WHEN** a file reaches its packet or NAL limit
- **THEN** omit subsequent units until the next rotation boundary, never splitting a unit or rotating on count alone.

#### Scenario: Short write
- **WHEN** storage fails mid-unit
- **THEN** discard that incomplete file and continue unaffected outputs.

**T14 checks**

- Offline: apply the [protocol](../../design.md#verification-protocol) to five AAC then five ALAC packets and two SPS/PPS-led groups of six NALs. With limits three and four require two files per stream containing exactly the first three packets or four NALs per group in order. Compare bytes independently. Repeat without video count for one file of twelve NALs and interrupt the second audio file to verify cleanup.
- Reference: compare suffixes, framing, parameter-set counting and boundary behavior, including unknown audio.
- Devices: change audio format and mirror orientation. Correlate files with actual format and parameter-set events, not gestures alone.
