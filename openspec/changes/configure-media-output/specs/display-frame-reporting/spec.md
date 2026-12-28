## ADDED Requirements

### Requirement: Separate display requests from observed frames
The receiver SHALL extend [M10 video profiles](../../../add-receiver-parity/specs/video-profiles/spec.md) without bypassing transform or HEVC validation. It SHALL request dimensions and refresh (`-s WxH[@R]`) separately from maximum frame rate (`-fps`) and overscan (`-o`, off by default). Reference defaults are 1920×1080 or 3840×2160 for HEVC, 60 Hz and 30 fps. Overscan is a sender flag, not an extra local crop.

#### Scenario: Independent settings
- **WHEN** a profile requests 60 Hz and 24 fps
- **THEN** the receiver keeps refresh and maximum frame rate independent

### Requirement: Window and frame statistics
Visible playback SHALL request a window by default and fullscreen (`-fs`) only on a capable display backend. Suppressed video SHALL create neither. The receiver SHALL expose per-session received, presented and dropped counts separately from opt-in sender performance reports (`-FPSdata`). It SHALL bound report parsing and never infer presentation from requested rates.

#### Scenario: Independent rates and statistics
- **WHEN** a caller selects 1280×720 at 60 Hz, 24 fps, overscan and sender reports
- **THEN** the profile advertises those distinct fields and a sender report updates only sender statistics

#### Scenario: Unsupported display or malformed report
- **WHEN** fullscreen cannot be honored or a rate exceeds 255
- **THEN** reject the requested profile without claiming fullscreen or wrapping a rate
- **WHEN** an oversized report arrives during valid playback
- **THEN** discard it without disturbing the picture or local counts

**T12 procedure**

- Offline: inspect the above profile with a fake display. Feed 48 frames in two virtual seconds and drop three deliberately. Expect 48 received, 45 presented and three dropped even after a sender reports 24 fps. Disable reports and expect zero sender events. Reconnect and verify zero counters. Check one window for visible playback and none for headless.
- Reference: compare profile fields, sender report enablement and window state with pinned UxPlay, including default H.264 and validated HEVC profiles.
- Device: verify windowed and fullscreen transitions on each claimed backend. Use a numbered border grid to check overscan and M10 transforms. Record sender reports, actual displayed cadence and drops separately. Missing reports are not zero fps.
