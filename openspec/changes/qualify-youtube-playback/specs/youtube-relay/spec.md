## ADDED Requirements

### Requirement: Real browser playback
The opt-in test SHALL use a fresh anonymous browser, require advancing playback and compare nonempty real audio and video through the built receiver. Verify with `python3 scripts/check_youtube.py` after a locked debug build. Do not run in hosted CI.

#### Scenario: Playing public fixture
- **WHEN** the official Blender upload plays, pauses, seeks and resumes
- **THEN** the browser provides changing frames and non-silent samples, the L16 publication returns exactly the original PCM and the H.264 publication decodes to identical frames

#### Scenario: Player blocked or capture invalid
- **WHEN** the clip is unavailable, restricted, replaced by an ad, frozen, silent, truncated or mismatched
- **THEN** exit nonzero, record the failure stage and do not substitute a generated fixture or persist source media
