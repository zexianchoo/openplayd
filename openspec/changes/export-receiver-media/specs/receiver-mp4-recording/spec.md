## ADDED Requirements

### Requirement: Explicit clear session recording
The library and standalone CLI SHALL offer opt-in recording (`-mp4 [base]`, default base `recording`) of authorized owned clear mirror and audio-only sessions, never direct HLS or protected content, under the [shared limits](../../design.md#shared-t14-contract).

#### Scenario: Session or format boundary
- **WHEN** recording ends or a format change requires a new mux configuration
- **THEN** finalize the current MP4 and use a fresh `base.number.format.mp4` for subsequent media, numbering from one and distinguishing H264/H265 or audio-only ALAC/AAC.

#### Scenario: Exclusion or failed finalization
- **WHEN** input is excluded or the muxer cannot write its trailer
- **THEN** publish nothing for that input, discard any unfinished file and preserve earlier completed files.

**T14 checks**

- Offline: follow the [protocol](../../design.md#verification-protocol) with separate two-second 30 fps mirror-with-sound and ALAC clips. Independently probe and decode both to EOF. Require 60 pictures and sound in the first, only audio in the second, durations within 50 ms and no decode errors. Switch codec, inject disk-full at close and replay direct HLS. Require one valid pre-switch file and zero additional files.
- Reference: compare names, track codecs, rollover and measured durations for each format.
- Devices: replay mirror and audio-only recordings independently after disconnect and reconnect. Check audible and visible markers within 50 ms.
