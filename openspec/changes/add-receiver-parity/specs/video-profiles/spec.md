## ADDED Requirements

### Requirement: Validated, route-specific video profiles
The receiver SHALL accept operator-selected dimensions, display refresh, maximum frame rate, presentation (windowed or full screen), fit or crop, rotation in quarter turns, horizontal and vertical flips, decoder preference (automatic, software or explicit hardware), display target and signed audio delay from -500 through +500 ms. It SHALL distinguish a mirror request from a direct playback output target. No profile SHALL change the system display mode or take over another display.

#### Scenario: Existing defaults
- **WHEN** no custom profile is supplied
- **THEN** mirroring still describes a 1920×1080 display at up to 30 fps, direct output remains 1280×720 at 30 fps and the default audio adjustment is zero

#### Scenario: Select and inspect a profile
- **WHEN** an operator configures both routes for supported 1920×1080 video at up to 60 fps on a 60 Hz display
- **THEN** mirror discovery and `/info` agree on supported capabilities, and direct video uses the selected output size and cadence without changing mirror settings
- **AND** status distinguishes the configured target from the measured stream rate, codec, output size and active decoder, including when a sender supplies only 30 fps

#### Scenario: Invalid or unavailable profile
- **WHEN** a setting is contradictory, exceeds the backend's pixel, frame rate or memory limits, or explicitly selects an unavailable decoder or display
- **THEN** reject it before advertising that configuration, without silently selecting another device or invalidating a previous working profile

### Requirement: Capability-gated rendering and sync
The receiver SHALL support 720p30 and 1080p30 H.264 profiles. It SHALL offer 1080p60 and optional HEVC mirroring up to 3840×2160 at 30 fps only with a validated decoder and output path. It SHALL preserve aspect ratio, bound memory and apply audio delay once per timeline without accumulating drift.

#### Scenario: HEVC selection
- **WHEN** HEVC is enabled and supported end to end
- **THEN** a compatible sender can select HEVC and an H.264-only sender can still use a supported H.264 profile
- **AND** without verified HEVC support no HEVC capability is advertised and unsupported streams are rejected without opening an output

#### Scenario: Rotate, adjust and seek
- **WHEN** the selected profile flips horizontally, rotates clockwise 90 degrees and delays audio by 40 ms
- **THEN** the receiver flips before rotating, fits with bars or crops as requested, and shifts audio 40 ms later than the unadjusted schedule even after a seek or format change
- **AND** negative delay shifts audio earlier relative to video, and no previous-generation frame appears after reset

#### Verification
For [11.5](../../tasks.md), feed marked corner patterns, known frame timestamps and synchronized pulses into memory sinks. Exercise landscape and portrait, ±40 ms, unavailable hardware, oversized dimensions, 30/60 fps and seek after a stall. Check corner order, format events, timestamp differences within one output frame, queue bounds and teardown. Re-run [direct continuity](../../../implement-direct-airplay-playback/harness.md) at each supported direct profile. Under T10 verify each claimed physical profile on the selected display only, check actual playback and T9 sync after accounting for intentional delay. Do not infer 4K or hardware acceleration from a configuration flag.
