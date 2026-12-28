## 1. Receiver and playback
- [x] 1.1 Document the supported direct handshake and clear source matrix. Write admission, ownership, size, redirect and cancellation tests first.
- [x] 1.2 Wire opt-in direct play, sender-assisted playlists and ordinary video to real output. Gate advertisement on support and preserve existing modes.
- [x] 1.3 Implement applied status, pause/resume, latest-seek-wins, timeline reset, bounded buffering and recovery, next clip, stop and reconnect. Prove stale events cannot publish.
- [x] 1.4 Run feature checks, add operator instructions and record sanitized evidence, limitations and rollback.

## 2. Local continuity harness
- [x] 2.1 Generate numbered moving video with audio markers in ordinary and HLS variants. Provide a loopback fault origin and real receiver/sink driver. No live Mac display, sound or LAN.
- [ ] 2.2 Cover the seek matrix and transition failure in `specs/playback-continuity/spec.md`, including latency, rebuffering, frozen output and audio-only advance. Prove positive and negative controls, cleanup and repeatability.
- [ ] 2.3 Exercise the opt-in YouTube player during playback where feasible. Record the exact route and any blocked steps separately from generated video and the earlier pre-publication relay.
- [x] 2.4 Document reproducible commands, bounded offline CI coverage, versions, per-case thresholds and measured results. Do not report mock-only passes as end-to-end.

## 3. Integration and device gates
- [x] 3.1 Run both fixture formats against the integrated receiver, repeat with injected network faults and compare with the healthy baseline. Confirm existing mirror and audio regression suites pass.
- [ ] 3.2 On an authorized idle Dell, verify direct iPhone YouTube and ordinary video separately per `../qualify-youtube-playback/specs/youtube-device/spec.md`. Verify mirroring separately, rollback and record remaining gaps. Do not cut over on local evidence alone.

## Evidence

**Section 2, December 28, 2026. Simulated sender, loopback server, outputs in memory.** All 38 cases passed, 19 in each format, in one run. Receiver 6212ada in e0d6247, two isolated Ubuntu runners with 4 cores, Rust 1.101.0, FFmpeg 8.0.1, [run 52238709170](https://github.com/zexianchoo/openplayd/actions/runs/52238709170), attempt 1. No result was taken on a busy machine. Commands, cases and limits are in [harness.md](harness.md).

Worst values in milliseconds, MP4 / HLS. Gaps are listed as MP4, then HLS. Limits: 3000 to the first output (5000 after a fault), 2000 for a gap, 150 between sound and picture.

| Case | Result | First output after a seek | Longest gap, pictures / sound | Sound against picture |
| --- | --- | --- | --- | --- |
| `control-healthy` | Pass | 102 / 184 | 40 / 40, 40 / 40 | 1 / 16 |
| `control-pause` | Pass | 93 / 155 | 40 / 40, 40 / 40 | 35 / 51 |
| `plant-repeat` | Pass | | | |
| `plant-gap` | Pass | | | |
| `plant-seek` | Pass | 90 / 147 | 40 / 40, 40 / 40 | 1 / 16 |
| `plant-silence` | Pass | | | |
| `journey` | Pass | 102 / 155 | 40 / 40, 40 / 160 | 54 / 121 |
| `delay` | Pass | 2063 / 2108 | 40 / 40, 40 / 80 | 1 / 16 |
| `drop` | Pass | 164 / 165 | 40 / 40, 40 / 40 | 93 / 114 |
| `missing-once` | Pass | 164 / 169 | 40 / 40, 41 / 40 | 98 / 121 |
| `stall-4s` | Pass | 94 / 151 | 40 / 40, 40 / 80 | 1 / 16 |
| `throttle` | Pass | 93 / 156 | 40 / 40, 40 / 40 | 1 / 16 |
| `seek-while-starved` | Pass | 99 / 159 | 40 / 40, 40 / 160 | 1 / 16 |
| `pause-while-starved` | Pass | 94 / 160 | 40 / 40, 42 / 40 | 1 / 16 |
| `stop-while-starved` | Pass | 93 / 153 | 40 / 40, 40 / 40 | 1 / 17 |
| `trickle-back` | Pass | 89 / 151 | 41 / 40, 40 / 80 | 12 / 17 |
| `trickle-seeks` | Pass | 94 / 151 | 40 / 40, 40 / 40 | 1 / 16 |
| `failed-replacement` | Pass | 89 / 155 | 40 / 40, 40 / 80 | 49 / 82 |
| `dead-origin` | Pass | 94 / 150 | 40 / 40, 40 / 40 | 1 / 17 |

- **Freeze detection:** each `plant` case reported the planted fault and no other, with the last advancing picture and sound.
- **Failures:** a dead server was reported after 12.1 / 12.0 s, a failed next clip after 9.6 s in both formats. The limit is 15 s.
- **Slow server (`throttle`):** after a seek, no picture came for 10.2 s, until the server was healthy again. The table shows that case's start and its playback after recovery.
- **Regression:** the mirror, audio and direct playback suites and the self-test passed at e0d6247 on Linux, macOS and Windows, [run 52237926868](https://github.com/zexianchoo/openplayd/actions/runs/52237926868). Tests that play films by URL run only on Linux.
- **One-off run:** the matrix used a temporary workflow that is not merged. Repeat it with `python3 scripts/check_continuity.py` on a quiet computer.

**Open in 2.2.** Every fault starts with a seek, so a buffer that runs dry during uninterrupted playback is not covered. Repeatability needs more than one run. Outputs are checked to be closed after a stop, worker threads are not counted.

**Open in 2.3.** The YouTube web player has no valid complete run. It never reaches openplayd.

No iPhone, native YouTube app, `ffplay` window, display, speaker or Dell was involved. Task 3.2 remains open.

**Section 1, December 26, 2026. Simulated only.** macOS arm64, stable Rust, FFmpeg 8.0. The sender is cidermill-airplay's, the origin is on loopback, and the films are generated with a number in every picture and a beep each second. No Apple device, YouTube, public server, LAN advertisement, visible window or audible sound was used. Requirements are in `specs/direct-airplay/spec.md`.

| Requirement | Check in `tests/direct.rs` | Observed |
| --- | --- | --- |
| Start and report playback | `a_file_plays_in_step_to_its_end`, `an_older_sender_starts_part_way_through` | Consecutive pictures to the last one. Every beep within 100 ms of its picture |
| Reject unsafe requests | `unsafe_sources_are_refused_without_being_contacted`, `claims_only_videos_and_refuses_them_before_pairing` | The private origin got no request. A valid video played next |
| Seek while playing or paused | `seeks_in_a_file_...`, `seeks_in_a_playlist_...` | First picture within 2 of the target, consecutive after that. Of five quick seeks only the last was shown. A paused seek wrote one picture and no sound |
| Recover or fail explicitly | `a_brief_outage_...`, `a_blocked_display_is_no_progress` | A segment missing four times cost no picture. A lasting outage ended with an error and closed outputs less than 15 s after the last picture |
| Replace or stop | `a_failed_replacement_...`, `only_the_sender_...` | No old picture after a failed replacement. Stop while loading took under 2 s. Disconnecting closed the outputs |
| Recover after a slow source | `seeking_back_to_a_segment_that_trickled_recovers`, `many_seeks_in_a_trickling_file_leave_room_to_recover` | Independent QA of `2c2173f` found both broken, 3 of 3 times, with a source that sent one byte each 500 ms. Fixed on December 27: the new tests fail without the fix, and QA's eight tests passed three times with it, recovering in under 0.5 s |
| Keep going on a slow source | `a_seek_waits_for_a_slow_segment_but_not_for_a_trickling_one`, `a_slow_file_loads_and_plays`, manual `a_source_too_slow_for_any_picture_ends_after_a_minute` | Independent QA of `6212ada` found that a seek failed after 12 s while data kept arriving. Fixed on December 27: a segment that took about 15 s to arrive then played, and one that trickled still ended within 15 s. A source too slow for any picture ended after 60.0 s. Both slow cases fail if arriving data is ignored. The segment case also fails if FFmpeg requests the next segment early |
| Sender-assisted playlists | `the_sender_supplies_playlists_...` | Both playlists came from the sender. Wrong and repeated answers were refused |

Run `cargo test --locked --features direct`. The direct tests passed in four consecutive runs. The mirror tests in `tests/native.rs` run beside direct playback in this build, and also passed without it (`--features discovery,mirroring`).

Two manual checks used SDL's dummy drivers:

- `SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy cargo test --locked --features direct --test direct -- --ignored ffplay` drives real `ffplay` through six seeks and two stops. It passed with no stall counted.
- `python3 scripts/check_player_delay.py --pictures --seconds 15 --runs 2`, also with `--warm 0`. `ffplay` held sound 35 to 40 ms longer than pictures. The receiver writes sound at least 35 ms ahead, which offsets this. Display and speaker delay are not included.

**Limits.** Output is fixed at 1280x720 and 30 pictures per second. After a seek in HLS, the first picture can be written twice. A grant lasts four hours, and playback ends with it. Closing the window counts as a failure. Not tested: Linux and Windows playback on a real screen, slow computers, HTTPS video servers, long videos and every Apple sender. Task 3.2 remains open.

**Rollback.** Stop openplayd with Ctrl+C and start the previous receiver. Without `--direct`, nothing here is advertised or accepted.
