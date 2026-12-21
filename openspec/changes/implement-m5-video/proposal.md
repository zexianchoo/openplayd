## Why

[Issue #6](https://github.com/zexianchoo/openplayd/issues/6) needs a way to test video framing and output failure independently of a sender. Exercise [M5](../migrate-uxplay-to-rust/tasks.md#6-m5-video-and-output) and [T5](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) alongside [M4 #5](https://github.com/zexianchoo/openplayd/issues/5) through one authorized media owner.

## What Changes

- Admit ordered synthetic RGBA8 fragments. Account for incomplete frames and recover at sync boundaries.
- Add null video output and optional paired GStreamer adapters. Exercise order, bounds, failure and cleanup without devices.
- Separate simulated offsets and native observations from outstanding A/V and physical results in [evidence](evidence.md).

## Capabilities

### New Capabilities
- `video-reassembly`: [6.1](specs/video-reassembly/spec.md), clear framing, admission, generations and format order.
- `renderer-validation`: [6.2](specs/renderer-validation/spec.md), bounded sink delivery, control acknowledgments and timing evidence.
- `native-audio-output`: [6.3](specs/native-audio-output/spec.md), timestamped PCM delivery, paired controls, backpressure and teardown.

### Modified Capabilities
None. No change to RTSP, advertised capabilities or listener defaults.

## Impact

New library components, synthetic tests and optional GStreamer binding. Default builds require no media SDK. No wire mirroring, audio decoding, protected playback or automatic device selection. See [tasks](tasks.md).
