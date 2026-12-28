## ADDED Requirements

### Requirement: Resolve and verify the media path
The library SHALL resolve parser (`-vp`), decoder (`-vd`), converter (`-vc`) and video sink (`-vs`) alongside the audio sink (`-as`). H.264 reference defaults are h264parse, decodebin, videoconvert and autovideosink with autoaudiosink. It SHALL distinguish automatic selection from forced libav software (`-avdec`, avdec_h264), explicit hardware and Video4Linux2 (`-v4l2`, v4l2h264dec with v4l2convert).

#### Scenario: Independent settings
- **WHEN** software H.264 decoding is forced
- **THEN** the selected decoder is avdec_h264 rather than an automatic hardware choice

### Requirement: Color policy and negotiated output
The receiver SHALL distinguish H.264 BT.709 colorimetry correction (`-bt709`) from full-range RGB output (`-srgb`, 0–255 rather than limited 16–235). Expose the platform/build default and explicit disable (`-srgb no`). Report actual negotiated format and decoder, not just the requested path.

#### Scenario: Explicit components
- **WHEN** the selected components support the profile and both sink formats
- **THEN** decoded frames and PCM reach their respective selected sinks on the session clock with the requested color policy

#### Scenario: Hardware unavailable or incompatible
- **WHEN** a forced decoder is missing or conversion cannot negotiate the selected sink format
- **THEN** report the failing stage, release both branches and never substitute software silently

**T12 procedure**

- Offline: resolve automatic, software, explicit and V4L2 plans against a fixture registry. Remove each component in turn and expect zero retained handles. With an installed software backend send ten owned H.264 bars and ten PCM blocks to memory sinks. Expect ten of each, matching timestamps, BT.709 metadata when requested and full-range black/white within two codes of 0/255. Repeat with correction disabled against the unmodified fixture path.
- Reference: compare actual component choices, color patches and range with pinned UxPlay for each OS/build default and override.
- Device: run each claimed software and hardware path through real audio and video sinks. Verify decoder activity, visible bars, audible markers and release after sink loss. Registry results cannot qualify hardware.
