## Why

Selecting AirPlay inside a video app is not screen mirroring. M6 exercises a library and local files, M9 handles mirrored frames, and the existing browser relay seeks before publication. None demonstrates that an iPhone can scrub a direct stream without freezing the receiver.

## What Changes

- Connect authorized sender playback requests, media acquisition and real audio/video output in an opt-in receiver mode. Preserve the default probe, audio and screen mirroring.
- Implement pause, rate, seek, buffer recovery, source replacement, status and teardown for clear on-demand HLS and ordinary seekable video.
- Add local end-to-end regression tests and a separate, opt-in YouTube journey. Keep device acceptance independent of local evidence.

## Capabilities

### New Capabilities
- `direct-airplay`: session-bound direct video reception and playback control.
- `playback-continuity`: measurable seek, buffering and freeze recovery on both video and YouTube journeys.

## Impact

Affects receiver negotiation, playback, output, diagnostics, offline tests and Dell qualification. No automatic switch on the TV. No protected playback, credential collection or media extraction. Related: `implement-m6-hls`, `implement-m9-mirroring`, `qualify-youtube-playback` and `integrate-receiver-runtime`.
