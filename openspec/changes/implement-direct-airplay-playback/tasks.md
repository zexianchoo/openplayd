## 1. Receiver and playback
- [x] 1.1 Document the supported direct handshake and clear source matrix. Write admission, ownership, size, redirect and cancellation tests first.
- [x] 1.2 Wire opt-in direct play, sender-assisted playlists and ordinary video to real output. Gate advertisement on support and preserve existing modes.
- [x] 1.3 Implement applied status, pause/resume, latest-seek-wins, timeline reset, bounded buffering and recovery, next clip, stop and reconnect. Prove stale events cannot publish.
- [x] 1.4 Run feature checks, add operator instructions and record sanitized evidence, limitations and rollback.

## 2. Local continuity harness
- [x] 2.1 Generate numbered moving video with audio markers in ordinary and HLS variants. Provide a loopback fault origin and real receiver/sink driver. No live Mac display, sound or LAN.
- [ ] 2.2 Cover the seek matrix and transition failure in `specs/playback-continuity/spec.md`, including latency, rebuffering, frozen output and audio-only advance. Prove positive and negative controls, cleanup and repeatability.
- [ ] 2.3 Exercise the opt-in YouTube player during playback where feasible. Record the exact route and any blocked steps separately from generated video and the earlier pre-publication relay.
- [ ] 2.4 Document reproducible commands, bounded offline CI coverage, versions, per-case thresholds and measured results. Do not report mock-only passes as end-to-end.

## 3. Integration and device gates
- [ ] 3.1 Run both fixture formats against the integrated receiver, repeat with injected network faults and compare with the healthy baseline. Confirm existing mirror and audio regression suites pass.
- [ ] 3.2 On an authorized idle Dell, verify direct iPhone YouTube and ordinary video separately per `../qualify-youtube-playback/specs/youtube-device/spec.md`. Verify mirroring separately, rollback and record remaining gaps. Do not cut over on local evidence alone.

## Evidence

**Section 2, December 28, 2026. Simulated sender, outputs in memory.** Harness 2f5741a with receiver 2c2173f, GitHub's Ubuntu runner, [run 52236232052](https://github.com/zexianchoo/openplayd/actions/runs/52236232052). Commands, cases and limits are in [harness.md](harness.md).

| Case | MP4 | HLS |
| --- | --- | --- |
| `plant-repeat`: a repeated picture while sound goes on must be found | Pass | Pass |
| `failed-replacement`: the next clip fails, then go back and seek | Pass | Pass |
| Slowest picture after a seek, 3000 ms allowed | 123 ms | 239 ms |
| Longest gap in pictures / sound, 2000 ms allowed | 40 / 40 ms | 40 / 80 ms |
| Largest distance between sound and picture, 150 ms allowed | 117 ms | 138 ms |

The self-test passed on all three systems in the same run. The Linux job took 544 of its 600 seconds, so it has no room for more cases.

Task 2.1 is complete. Tasks 2.2 to 2.4 and 3.1 stay open: the other cases have no valid result with this receiver. A full local run at 13f3df6 is void, because the laptop slept 74 times during it. `trickle-back` and `trickle-seeks` have not run yet.

**Section 1, December 26, 2026. Simulated only.** macOS arm64, stable Rust, FFmpeg 8.0. The sender is cidermill-airplay's, the origin is on loopback, and the films are generated with a number in every picture and a beep each second. No Apple device, YouTube, public server, LAN advertisement, visible window or audible sound was used. Requirements are in `specs/direct-airplay/spec.md`.

| Requirement | Check in `tests/direct.rs` | Observed |
| --- | --- | --- |
| Start and report playback | `a_file_plays_in_step_to_its_end`, `an_older_sender_starts_part_way_through` | Consecutive pictures to the last one. Every beep within 100 ms of its picture |
| Reject unsafe requests | `unsafe_sources_are_refused_without_being_contacted`, `claims_only_videos_and_refuses_them_before_pairing` | The private origin got no request. A valid video played next |
| Seek while playing or paused | `seeks_in_a_file_...`, `seeks_in_a_playlist_...` | First picture within 2 of the target, consecutive after that. Of five quick seeks only the last was shown. A paused seek wrote one picture and no sound |
| Recover or fail explicitly | `a_brief_outage_...`, `a_blocked_display_is_no_progress` | A segment missing four times cost no picture. A lasting outage ended with an error and closed outputs less than 15 s after the last picture |
| Replace or stop | `a_failed_replacement_...`, `only_the_sender_...` | No old picture after a failed replacement. Stop while loading took under 2 s. Disconnecting closed the outputs |
| Recover after a slow source | `seeking_back_to_a_segment_that_trickled_recovers`, `many_seeks_in_a_trickling_file_leave_room_to_recover` | Independent QA of `2c2173f` found both broken, 3 of 3 times, with a source that sent one byte each 500 ms. Fixed on December 27: the new tests fail without the fix, and QA's eight tests passed three times with it, recovering in under 0.5 s |
| Sender-assisted playlists | `the_sender_supplies_playlists_...` | Both playlists came from the sender. Wrong and repeated answers were refused |

Run `cargo test --locked --features direct`. The direct tests passed in four consecutive runs. The mirror tests in `tests/native.rs` run beside direct playback in this build, and also passed without it (`--features discovery,mirroring`).

Two manual checks used SDL's dummy drivers:

- `SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy cargo test --locked --features direct --test direct -- --ignored` drives real `ffplay` through six seeks and two stops. It passed with no stall counted.
- `python3 scripts/check_player_delay.py --pictures --seconds 15 --runs 2`, also with `--warm 0`. `ffplay` held sound 35 to 40 ms longer than pictures. The receiver writes sound at least 35 ms ahead, which offsets this. Display and speaker delay are not included.

**Limits.** Output is fixed at 1280x720 and 30 pictures per second. After a seek in HLS, the first picture can be written twice. A grant lasts four hours, and playback ends with it. Closing the window counts as a failure. Not tested: Linux and Windows playback on a real screen, slow computers, HTTPS video servers, long videos and every Apple sender. Task 3.2 remains open.

**Rollback.** Stop openplayd with Ctrl+C and start the previous receiver. Without `--direct`, nothing here is advertised or accepted.
