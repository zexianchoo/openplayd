## ADDED Requirements

### Requirement: Measure decoded output through both entry points
The offline suite SHALL exercise the library consumer and shipped binary via an external sender, real decoder and isolated selected sinks. It SHALL judge progress from independent frame and audio markers at the output, not acknowledgments or reported position.

#### Scenario: Recovery on generated media
- **WHEN** a final seek supersedes earlier requests during a verified input outage
- **THEN** the selected clip resumes at the last target within the applicable recovery budget, with matching sound and no stale samples

#### Scenario: Unobserved fault
- **WHEN** a stall was requested but the fixture did not withhold the required data
- **THEN** the fault case cannot pass even if playback completes

#### Scenario: Broken detector
- **WHEN** a planted repeated frame, gap, frozen seek or missing sound is not detected, or an intentional pause is called a freeze
- **THEN** the run is invalid and cannot supply passing evidence

#### Scenario: Disabled path
- **WHEN** a sender requests an unavailable route
- **THEN** it is not advertised and the attempt produces neither unintended output nor a session leak

#### Verification
For [16.2](../../tasks.md), follow [offline execution](../../runbook.md#offline-execution) and [measurements](../../runbook.md#measurements). Save first mismatch, timestamps and output counts separately for each driver, format and backend.
