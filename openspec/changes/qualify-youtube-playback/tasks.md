## 1. Browser relay
- [x] 1.1 Run the [public player relay](specs/youtube-relay/spec.md), record real playback and independent receive comparisons.

### 2026-12-21: macOS arm64, receiver 295d583

Run `cargo build --locked --bin openplayd` then `python3 -B scripts/check_youtube.py` as described in the [README](../../../docs/receiver-guide.md#run-the-youtube-end-to-end-relay-check). Headless Chrome 159.0.8154.112, Playwright Python 1.66.1, FFmpeg 8.0, no account. The source was the public Blender Foundation upload named in the design. Nothing from the browser was saved to the repository. The first playback paused at 36.79 seconds and the second at 36.51 seconds. Both sought to 65 seconds and played for three more seconds. The player supplied an in-memory WebM sample, from which FFmpeg converted up to two seconds of each track.

| Run | L16 sent and received | H.264 decoded before and after publication | Outcome |
| --- | --- | --- | --- |
| Initial relay | 352,096 bytes | 20 frames, 1,728,000 YUV bytes | Exact |
| Shared sender, stricter audible-content and moving-image checks | 352,272 bytes | 20 frames, 1,728,000 YUV bytes | Exact |

Each comparison uses the **same** sample on both sides. Browser scheduling and source quality vary, so do not use hashes or byte counts from another run as the oracle. The receiver handled separate interleaved TCP sessions, not simultaneous synchronized tracks. The player controls were exercised before the relay. `CI=true` rejected the test before browser launch. The original generated FFmpeg test also passed with the shared publisher.

## 2. Direct sender
- [ ] 2.1 Complete [native YouTube AirPlay](specs/youtube-device/spec.md) on authorized hardware. Blocked: there is no independent device run. The opt-in `--direct` mode accepts a direct media URL, but only a simulated sender has used it, with generated clips. See its [evidence](../implement-direct-airplay-playback/tasks.md#evidence). No iPhone and no native YouTube app has been tested. The experimental `--mirror` mode carries screen mirroring only.

[Native pairing (M8)](../implement-m8-pairing/tasks.md) is a prerequisite, not a direct playback result. Record YouTube viewed through [OS screen mirroring (M9)](../implement-m9-mirroring/specs/mirror-device/spec.md) separately. Neither M9 nor the browser relay completes 2.1.
