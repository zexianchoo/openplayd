## Why

Synthetic color bars cannot show that output from a real YouTube player reaches the receiver. Track the distinction between that check and selecting a native AirPlay target.

## What Changes

Add an opt-in, local browser-to-RTSP test for the public Blender Foundation film and a separate physical sender procedure. Refs #6 and #8. No account, device selection, persistent captures, server-side downloads or CI traffic.

## Capabilities

### New Capabilities
- `youtube-relay`: compare short, clear browser audio and video through separate loopback RTSP sessions.
- `youtube-device`: require actual AirPlay sender evidence before claiming compatibility.

## Impact

Only the opt-in script contacts YouTube. No new Rust dependencies, service defaults, publishing or CI jobs.
