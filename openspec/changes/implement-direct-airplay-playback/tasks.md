## 1. Receiver and playback
- [x] 1.1 Document the supported direct handshake and clear source matrix. Write admission, ownership, size, redirect and cancellation tests first.
- [x] 1.2 Wire opt-in direct play, sender-assisted playlists and ordinary video to real output. Gate advertisement on support and preserve existing modes.
- [x] 1.3 Implement applied status, pause/resume, latest-seek-wins, timeline reset, bounded buffering and recovery, next clip, stop and reconnect. Prove stale events cannot publish.
- [x] 1.4 Run feature checks, add operator instructions and record sanitized evidence, limitations and rollback.

## 2. Local continuity harness
- [x] 2.1 Generate numbered moving video with audio markers in ordinary and HLS variants. Provide a loopback fault origin and real receiver/sink driver. No live Mac display, sound or LAN.
- [x] 2.2 Cover the seek matrix and transition failure in `specs/playback-continuity/spec.md`, including latency, rebuffering, frozen output and audio-only advance. Prove positive and negative controls, cleanup and repeatability.
- [x] 2.3 Exercise the opt-in YouTube player during playback where feasible. Record the exact route and any blocked steps separately from generated video and the earlier pre-publication relay.
- [x] 2.4 Document reproducible commands, bounded offline CI coverage, versions, per-case thresholds and measured results. Do not report mock-only passes as end-to-end.

## 3. Integration and device gates
- [x] 3.1 Run both fixture formats against the integrated receiver, repeat with injected network faults and compare with the healthy baseline. Confirm existing mirror and audio regression suites pass.
- [ ] 3.2 On an authorized idle Dell, verify direct iPhone YouTube and ordinary video separately per `../qualify-youtube-playback/specs/youtube-device/spec.md`. Verify mirroring separately, rollback and record remaining gaps. Do not cut over on local evidence alone.

## Evidence

**Section 2, December 28, 2026. Simulated sender, loopback server, outputs in memory.** Every case passed twice, 86 of 86 results: 42 in MP4, 44 in HLS. Receiver b718cbe with the harness at c6b9ec8, two isolated Ubuntu runners with 4 cores, Rust 1.101.0, FFmpeg 8.0.1, [run 52249215403](https://github.com/zexianchoo/openplayd/actions/runs/52249215403). No result was taken on a busy machine. Commands, cases and limits are in [harness.md](harness.md).

Worst values in milliseconds, MP4 / HLS. Gaps are listed as MP4, then HLS. Limits: 3000 to the first output (5000 after a fault), 2000 for a gap, 150 between sound and picture.

| Case | Passed, MP4 / HLS | First output after a seek | Longest gap, pictures / sound | Sound against picture |
| --- | --- | --- | --- | --- |
| `control-healthy` | 2 of 2 / 2 of 2 | 102 / 143 | 40 / 40, 40 / 40 | 1 / 17 |
| `control-pause` | 2 of 2 / 2 of 2 | 102 / 136 | 41 / 40, 40 / 40 | 35 / 52 |
| `plant-repeat` | 2 of 2 / 2 of 2 | | | |
| `plant-gap` | 2 of 2 / 2 of 2 | | | |
| `plant-seek` | 2 of 2 / 2 of 2 | 94 / 139 | 40 / 40, 40 / 40 | 1 / 16 |
| `plant-silence` | 2 of 2 / 2 of 2 | | | |
| `journey` | 2 of 2 / 2 of 2 | 96 / 139 | 40 / 40, 40 / 120 | 81 / 86 |
| `delay` | 2 of 2 / 2 of 2 | 2066 / 2060 | 40 / 40, 40 / 80 | 1 / 17 |
| `drop` | 2 of 2 / 2 of 2 | 160 / 161 | 40 / 40, 40 / 80 | 1 / 17 |
| `missing-once` | 2 of 2 / 2 of 2 | 160 / 157 | 40 / 40, 40 / 80 | 1 / 17 |
| `stall-4s` | 2 of 2 / 2 of 2 | 94 / 135 | 40 / 40, 40 / 80 | 1 / 17 |
| `throttle` | 2 of 2 / 2 of 2 | 94 / 135 | 40 / 40, 40 / 40 | 1 / 17 |
| `slow` | 2 of 2 / 2 of 2 | 94 / 138 | 40 / 40, 40 / 40 | 1 / 17 |
| `slow-6s-segments` | HLS only, 2 of 2 | 135 | 40 / 40 | 17 |
| `run-dry` | 2 of 2 / 2 of 2 | 94 / 138 | 40 / 40, 40 / 40 | 35 / 52 |
| `seek-while-starved` | 2 of 2 / 2 of 2 | 98 / 133 | 40 / 40, 40 / 160 | 1 / 17 |
| `pause-while-starved` | 2 of 2 / 2 of 2 | 98 / 140 | 40 / 40, 40 / 40 | 1 / 17 |
| `stop-while-starved` | 2 of 2 / 2 of 2 | 98 / 153 | 40 / 40, 40 / 40 | 1 / 17 |
| `trickle-back` | 2 of 2 / 2 of 2 | 94 / 139 | 41 / 40, 40 / 80 | 17 / 17 |
| `trickle-seeks` | 2 of 2 / 2 of 2 | 98 / 139 | 40 / 40, 40 / 40 | 1 / 17 |
| `failed-replacement` | 2 of 2 / 2 of 2 | 94 / 139 | 40 / 40, 40 / 80 | 52 / 56 |
| `dead-origin` | 2 of 2 / 2 of 2 | 94 / 139 | 40 / 40, 40 / 40 | 1 / 17 |

- **Freeze detection:** each `plant` case reported the planted fault and no other, with the last advancing picture and sound.
- **Slow connection:** `slow`, `slow-6s-segments` and `run-dry` also passed three times each in an earlier run, 15 of 15, [run 52245024151](https://github.com/zexianchoo/openplayd/actions/runs/52245024151). That run passed the whole matrix twice as well. The longest pause was 9.1 s in MP4, 5.1 s in HLS and 12.5 s with 6 s segments. The connection delivers less than playback needs, so pauses are expected. The table shows these cases before the fault and after recovery.
- **Before the fix:** receiver 6212ada failed `slow-6s-segments` 2 of 2 times after 12.1 s although data kept arriving, and passed the other 84 results, [run 52243579531](https://github.com/zexianchoo/openplayd/actions/runs/52243579531).
- **Failures:** a dead server was reported after 12.1 s, a failed next clip after 9.5 s. The limit is 15 s.
- **Cleanup:** after every stop, the receiver had no more threads and no more child processes than before the first clip. During playback both were visible.
- **Corrected measurement:** until 1700246 the harness could time sound up to 150 ms too early. Sound offsets recorded before that are not comparable, including those of the first matrix, [run 52238709170](https://github.com/zexianchoo/openplayd/actions/runs/52238709170).
- **One-off runs:** the matrices used a temporary workflow that is not merged. Repeat them with `python3 scripts/check_continuity.py --runs 2` on a quiet computer.

**Reference player, Chrome 159.0.8154.58 on Linux, December 28, 2026.** This checks the harness and says nothing about openplayd, AirPlay or a device. Chrome's own limits below are exact, apply only to Chrome and are never counted as passes.

| Harness | MP4 | HLS | Run |
| --- | --- | --- | --- |
| c2f20a3, every case twice | 36 passed, 6 known limits | 35 passed, 8 known limits, **1 failed** | [52247191414](https://github.com/zexianchoo/openplayd/actions/runs/52247191414) |
| dd12961, `journey` five times | 5 passed | 5 passed | [52251953248](https://github.com/zexianchoo/openplayd/actions/runs/52251953248) |

- **Known limits:** `missing-once`, `trickle-back` and `dead-origin` in both formats, and `trickle-seeks` in HLS.
- **The failure is a Chrome bug:** in `journey`, Chrome stopped with "Loaded ranges conflict with media time" after the seek from 60 to 38 s, although the server had delivered both segments. It happened in 7 of 100 repeats, each time when the seek came 1 to 6 ms after Chrome began to refill its buffer, [run 52250354422](https://github.com/zexianchoo/openplayd/actions/runs/52250354422).
- **Change:** three steps of `journey` now play for 6.0 instead of 6.5 s, which moves the seek away from that moment. The same seek then failed 0 of 100 times, [run 52251949512](https://github.com/zexianchoo/openplayd/actions/runs/52251949512). No limit was changed, and this failure is not a known limit, so it would still fail the check.
- **Receiver with the new timing:** `journey` passed 5 of 5 times in both formats, in the same run as Chrome's. The table above was measured with 6.5 s. The complete Chrome matrix was not repeated after the change.

**Task 2.3, YouTube's own web player, December 28, 2026.** Anonymous headless Chrome 159 on macOS, Big Buck Bunny and Sintel. No control reached openplayd, and this says nothing about AirPlay. The Mac was busy, load 21 to 24 on 8 cores.

| Step | Result | First new picture after | Longest gap, pictures / sound |
| --- | --- | --- | --- |
| Start | Pass | 0.12 s | 0.30 / 0.25 s |
| Pause and resume | Pass | 0.04 s | 0.03 / 0.06 s |
| Seek forward, backward | Pass | 0.02 s | 0.13 / 0.06 s |
| Four seeks | Pass | 0.05 s | 0.10 / 0.06 s |
| Scrub | Pass | 0.05 s | 0.07 / 0.06 s |
| Next film, then seek | Pass | 0.06 s after the seek | 0.05 / 0.06 s |
| Run dry offline, then recover | Pass | 1.51 s after the network returned | 0.08 / 0.06 s |
| Seek to 300 s | **Blocked** | YouTube: "Something went wrong" | Not tested |

Independent QA got the same results with its own copy of the last three steps. It also found that the unchanged script took Sintel's motionless opening for a freeze. The script now judges that film from 4 s on.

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
