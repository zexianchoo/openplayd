## ADDED Requirements

### Requirement: Native YouTube sender evidence
Only direct playback from an independent sender SHALL be counted as YouTube AirPlay evidence. Document device model, OS, app or browser version, receiver revision, backend, selected route, observed duration and teardown. Use an authorized trusted network and a public clear test clip.

#### Scenario: Direct playback
- **WHEN** a tester chooses openplayd in the sender's AirPlay output picker while playing the official Blender film in YouTube
- **THEN** verify 60 seconds of moving video and audible audio, pause and resume, seek forward and back, stop and reconnect, and successful teardown within two seconds of stop
- **AND** record direct media playback and OS screen mirroring as separate routes, with output sync observed separately from callback timing

#### Scenario: Unsupported route
- **WHEN** only a generic Cast target, browser relay, OPTIONS probe or unpaired receiver is available
- **THEN** keep the case blocked, record the first unavailable step and do not mark direct AirPlay as passed
