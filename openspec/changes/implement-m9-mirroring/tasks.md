[M9 #21](https://github.com/zexianchoo/openplayd/issues/21) · [Prerequisite M8 #20](https://github.com/zexianchoo/openplayd/issues/20) · [Parent tasks 10.1 and 10.2](../migrate-uxplay-to-rust/tasks.md) · [Parent design](../migrate-uxplay-to-rust/design.md) · [T9 test plan](../migrate-uxplay-to-rust/testing.md)

## 10. M9 Native iPhone and Mac screen mirroring

- [ ] 10.1 Implement [mirror-session](specs/mirror-session/spec.md): opt-in native negotiation after M8 authorization, selected physical outputs, bounded shared-clock A/V, format recovery, failure and interruption cleanup. Verify the offline success and rejection cases before physical trials.
- [ ] 10.2 Qualify [mirror-device](specs/mirror-device/spec.md): run T9 independently on a physical iPhone and Mac for each claimed receiver and backend. Record physical synchronization, format changes, interruption, stop and reconnect. Separate YouTube routes and attach sanitized evidence to #21 for [#8](https://github.com/zexianchoo/openplayd/issues/8).
- [ ] 10.3 Prepare a [Debian trial](specs/debian-trial/spec.md): a CI build for Debian 13 and a script that checks the machine and starts `--mirror --sound` without touching UxPlay. CI checks both in a container. Stays open until it has run on a real machine.

Progress on 10.1 as of December 25, 2026. The checked parts are in `main` behind the `mirroring` build feature, and the opt-in `--mirror` mode uses them. They were merged in [#30](https://github.com/zexianchoo/openplayd/pull/30) (setup replies and video decryption), [#32](https://github.com/zexianchoo/openplayd/pull/32) (video session), [#33](https://github.com/zexianchoo/openplayd/pull/33) and [#35](https://github.com/zexianchoo/openplayd/pull/35) (sound), and [#34](https://github.com/zexianchoo/openplayd/pull/34) and [#36](https://github.com/zexianchoo/openplayd/pull/36) (`--mirror` and its player). A Mac's sound needed [#38](https://github.com/zexianchoo/openplayd/pull/38):

- [x] Fixed `/fp-setup` replies (`src/auth/fairplay/`), refusing a wrong length, version or mode.
- [x] Pairing-derived video key and frame decryption (`src/media/sealed.rs`), stopping on the first frame that fails. Tested against packets from an independent sender.
- [x] Video-only session negotiation and cleanup (`src/mirror/`) and one bounded `ffplay` window (`src/output/player.rs`). Tested with a simulated sender and [one Mac run](#--mirror-with-a-real-mac-december-25-2026).
- [x] Opt-in sound with `--sound` (`src/mirror/sound.rs`, `src/media/eld.rs`): one AAC-ELD stream, alone or beside video, with refusals and teardown. Tested with a simulated sender, and a test build received sound from [one Mac](#--mirror---sound-with-a-real-mac-december-25-2026). Nobody has listened to it yet.
- [x] Sound advertisement with `--sound` only ([bits 9 and 21](design.md#mirrored-sound)).
- [x] Picture format changes: when the sequence set changes, frames that depend on the old one are dropped until the next full picture (`src/mirror/stream.rs`). Sequence and picture parameter sets inside a dropped frame still reach the player, without its picture data. This includes the start of a stream, so if no full picture follows, none is shown. Tested with a simulated sender only. Before the parameter sets were kept, QA separately decoded all 180 frames of a landscape, portrait, landscape stream with `ffmpeg`. No Mac or iPhone has been tried with this change.
- [x] A selected sound output with `--sound DEVICE`, checked at startup (`src/output/player.rs`). Unit tests use stand-in players. [Checked with silence](#--sound-device-with-real-outputs-december-25-2026) on one Mac's outputs, not on Windows or Linux, and not with an Apple sender.
- [x] Sound timed to the picture by the sender's clock (`src/mirror/sync.rs`). In a simulated real-time session, sound came out about 5 ms after its picture was handed over, for pictures that took 20 or 120 ms to arrive, against 137 ms too early without sync packets. This does not include the players, a display or a speaker, and no Apple sender has been tried.
- [x] Sound timing after a sender clock restart, one wrong picture time or a network stall (`src/mirror/sync.rs`, `src/mirror/sound.rs`). Tested with simulated input only: `cargo test --locked --features discovery,mirroring --lib mirror::`. Whether an Apple sender's clock ever steps back or its picture times leave order is unknown.
- [ ] One owner for both streams, as [mirror-session](specs/mirror-session/spec.md) requires, and measured delay at the display and speaker.

Check with `cargo test --locked --features discovery,mirroring`.

## Evidence

### iPhone mirror counters, December 30, 2026 UTC

On macOS 27.3 arm64, the debug binary built with `--features direct,artwork` from the same tree as `cb60183` ran with `--metrics 127.0.0.1:<metrics-port> --mirror --bind <LAN-IP>:<port> --null-sound`. Select openplayd in the iPhone Screen Mirroring picker and pair using the terminal PIN. Only aggregate counters were collected.

At 536 seconds of receiver uptime (not stream duration), the counters showed three successful and three unsuccessful pairing attempts, three mirror starts and two ends. The first session submitted 205 frames, the second added none and the third was still active. Cumulative totals: 2,511 video frames submitted, one drop reported and 7,560,960 PCM channel samples sent to the null output. The operator reported a picture but no sound. **The null output discards audio.** These samples do not establish non-silent content, speaker playback or A/V sync. The cause of the first two session endings was not established.

Repeat with `--sound "MacBook Air Speakers"` instead of `--null-sound` for an audible check on this Mac. Confirm the selected speaker by listening, independently of counter movement. T9 remains open pending physical measurements.

### Physical iPhone to Mac, December 29, 2026 UTC

**Pairing and visible screen: pass for this run.** Build `f81bad1` on macOS 27.3 arm64, Rust debug `--features discovery,mirroring`, FFmpeg 8.0; binary SHA-256 `8dedd29082cb30968a82b9b0b70b6e2518584285546d159181a7bfe8bd2ed4f2`. Run `openplayd --mirror --bind <LAN-IP>:<port> --null-sound` in a terminal. Select openplayd from the iPhone Screen Mirroring picker and enter the receiver PIN on the phone. No persistent trust.

A second host resolved the matching native service. The receiver opened its H.264 `ffplay` child and active connections; the player remained present for over two minutes before the session ended. **The operator confirmed seeing the iPhone screen on the Mac.** WindowServer visibility queries did not establish presentation; the confirmation is from the operator, not a frame counter. No phone contents, PIN or identifiers retained.

This result is for the PIN flow, not guest access or direct playback. The iOS version, cause of disconnect, rotation, frame cadence, latency, speaker output, sync and reconnect were not established. No full T9 pass.

### First PCM frame, December 28, 2026

At `c66348c` on macOS 27.3 arm64, `python3 scripts/check_player_delay.py --only sound --runs 1 --seconds 8` with the new first-frame check failed: `ffplay` 8.0 handed stereo frame 4096 to SDL first, skipping about 93 ms. This uses only generated numbered frames and SDL's disk driver, not a physical device or an Apple sender.

| Sound options tested on the same eight seconds of PCM | First stereo frame in two runs | Median delay after two seconds |
| --- | --- | --- |
| Previous `-fflags nobuffer -probesize 32 -analyzeduration 0` | 4096, 4096 | 46, 45 ms |
| Remove only `-fflags nobuffer` | 0, 0 | 164, 118 ms |
| Replace the three options with `-nofind_stream_info` | 0, 0 | 45, 46 ms |

The receiver already specifies rate, channels and sample format. It now skips stream analysis and checks the same flags at startup. Repeat the command above for the new default, or pass the full previous `SOUND_ARGS` with `--sound-args` for comparison. The final comparison saw frame 4096 with the old flags and frame 0 with the new ones. With stdin kept open, the final 480-frame marker was still missing in both. Two 12 s runs with `--runs 2 --seconds 12 --fps 30` also started sound at frame 0. They missed 7 and 3 of 360 pictures respectively and one audio marker each. The simulated sink reported 0 and 12 ms of silent gaps after the first two seconds. The check measures player startup, not complete or synchronized playback.

`cargo test --locked --features discovery,mirroring --lib unsupported_pcm_startup_option_fails_the_output_check` first reported an unexpected success from a stand-in lacking the option, then passed. The full `discovery,mirroring` and `direct` suites and all-target Clippy passed. `SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy cargo test --locked --features direct --test direct ffplay_keeps_up_unseen_through_seeks_and_stops -- --ignored` passed too. The Debian wrapper accepted the new arguments on macOS with dummy SDL and reported a missing output name. `bash -n scripts/check_debian_bundle.sh` passed, not a Debian container or device test. T9 remains open.

### Merged code, simulated only

[PR #30](https://github.com/zexianchoo/openplayd/pull/30) reports 156 passing tests with `discovery,mirroring` on macOS. The frame tests use synthetic secrets and an independent sender, not device captures.

### Second sound stall, December 28, 2026

Windows run 52244912045 failed on frame 1 of the healthy lead-in, before either simulated stall. A 68 ms pause after deciding to play frame 0 reproduced the same mismatch locally. The receiver legitimately drops frames over 50 ms late. The test now drives the speaker with explicit arrival and playback times, still comparing all six decoded lead-in frames and requiring an empty queue and no backlog output. Normal playback still reads `Instant::now` for each frame. The other network tests retain real UDP and the system clock.

`cargo test --locked --features discovery,mirroring --lib a_second_stall_does_not_play_its_backlog` passed with the same planted pause. Separately disabling late dropping or preventing the gap reset each failed with `old frames played`. The unmodified mirroring suite and Clippy passed on macOS. No physical sender or output was used.

### Debian 13 trial build in a container, December 25, 2026

[CI run 51913817773](https://github.com/zexianchoo/openplayd/actions/runs/51913817773) on `3c836f7` built the artifact and ran `scripts/check_debian_bundle.sh`. The container had a headless labwc session, a silent PulseAudio output and a stand-in for systemd.

- The packed build started, listened and stopped with exit code 0. Every refusal in the [spec](specs/debian-trial/spec.md) that the script tests appeared.
- `back` started the stand-in service after a hangup, a kill and no stop, each time with a leftover player that ignored the first signal.
- Debian's `ffplay` drew a full-screen Wayland window. Its peak memory was 237 MB for 1080p video and 52 MB for sound.

No sender connected. A TV, a speaker, PipeWire and a real systemd were not tested.

### `--mirror` with a real Mac, December 25, 2026

The release build ran on the same Mac as the sender.

| Commit | Result |
| --- | --- |
| `3983bba` | Pairing, `/fp-setup`, session `SETUP` and `RECORD` succeeded. The Mac then stopped without a stream `SETUP`. Its log said `Display description count: 0`, because `/info` had no `displays` entry. |
| `4a407c2` | With one 1920x1080 display in `/info`, the Mac started a screen stream. The `ffplay` window showed the desktop and a moving test pattern for 33 seconds. SIGINT ended the session and closed the window. |

Delay and frame rate were not measured. Rotation, reconnect, long runs and iPhone mirroring were not tested.

### `--mirror --sound` with a real Mac, December 25, 2026

Local test builds ran on the same Mac as the sender. They could add feature bits to the ones in `--mirror`, and measured the level and pitch of each second of decoded sound. They are not in `main`. The Mac played a test video with a quiet 1 kHz tone. The receiver's `ffplay` used a dummy audio output, so nothing was heard.

| Added bits | Result |
| --- | --- |
| 9 | Video only. The Mac did not ask for sound. |
| 21 | Video only. The Mac did not ask for sound. |
| 9 and 21, first try | The Mac asked for one type 96 stream with `ct` 8, `spf` 480, `sr` 44100 and `audioFormat` 0x1000000, but no `shk`. The receiver refused that with 400, and the Mac gave up. |
| 9 and 21, with the key derived from the pairing | **Sound received.** The Mac mirrored and sent sound. The first second measured about 1036 Hz, and the next 23 were 1000 Hz at a constant level. |

The Mac repeated whole packets, and the repeats were dropped. A real speaker, delay, sound and picture timing, long runs and an iPhone were not tested.

### `--sound DEVICE` with real outputs, December 25, 2026

FFmpeg 8.0 and SDL 2.32.10 on one Mac, with silence and no sender. Each run used an address this Mac does not have, so a run that passed the sound check stopped at the listener and advertised nothing.

| Option | Result |
| --- | --- |
| `--sound` with each of three output names: built-in speakers, a DisplayPort monitor and a Bluetooth device | Passed the sound check |
| `--sound` alone | Passed the sound check |
| The speakers' name in lower case | Refused at startup |
| The name of a microphone | Refused at startup |

Nobody listened, so this does not show which output played. Windows, Linux, unplugging an output and an Apple sender were not tested.

### Video player catch-up, December 25, 2026

`scripts/check_player_delay.py` starts `ffplay` with the arguments in `src/output/player.rs`, unseen and silent, and feeds it numbered frames in real time. SDL's dummy driver saves each picture it is given, which shows when `ffplay` drew it. **The delays leave out the display.** The media is synthetic 1080p H.264, not a device capture, and SDL draws it in software. These runs used FFmpeg 8.0 and SDL 2.32.10.

The old arguments spaced frames 1/60 s apart and never dropped one. After a stall, `ffplay` could draw waiting frames at 60 per second at most, so a 30 fps stream caught up slowly and a 60 fps stream never did. The new ones space frames 1 ms apart and add `-framedrop`. Neither change was enough alone at 60 fps.

Each run lasted 15 s, and `ffplay` was paused for 1 s after 5 s. The four sets of arguments took turns, three runs each. Each cell lists the three runs.

| Input | Arguments | Median delay, ms | Pictures over 200 ms late | Frames drawn |
| --- | --- | --- | --- | --- |
| 60 fps | Old | 1343, 1556, 1501 | 98%, 97%, 97% | 885, 874, 879 of 900 |
| 60 fps | 1 ms spacing only | 1309, 1533, 1369 | 90%, 96%, 93% | 874, 859, 858 of 900 |
| 60 fps | `-framedrop` only | 1109, 1302, 1101 | 68%, 91%, 67% | 684, 568, 634 of 900 |
| 60 fps | Both (new) | 687, 34, 712 | 75%, 13%, 72% | 531, 676, 537 of 900 |
| 30 fps | Old | 606, 49, 48 | 89%, 14%, 21% | 449, 449, 449 of 450 |
| 30 fps | Both (new) | 51, 48, 47 | 9%, 4%, 6% | 387, 424, 404 of 450 |

The Mac was busy with other builds, with a load average of 8 to 22 on 8 cores, so compare rows rather than trusting single figures. At 60 fps the new arguments still stayed late in two of three runs. The cause of that is not known. No real sender was used.

### Sound player start delay, December 25, 2026

The same script writes numbered samples in real time and reads what `ffplay` hands to SDL's disk driver. **The delays leave out the audio device and Bluetooth.**

FFmpeg's WAV reader waits for the first 64 KiB of samples, 371 ms, to check for S/PDIF. `ffplay` never makes up that wait, so all later sound was late. The same check is in the FFmpeg 7.1 and 8.0 source. The new arguments read raw PCM and skip the WAV header.

| Arguments | Median delay in four 10 s runs, ms | Silent gaps after the first 2 s |
| --- | --- | --- |
| Old | 332, 306, 310, 308 | None |
| New | 45, 45, 45, 47 | None |

Old and new took turns, with FFmpeg 8.0. The new options are in the 7.1 source, but were not run there. They need FFmpeg 5.1. With 8.0, an unknown option made `ffplay` exit with an error, which the startup sound check treats as a failure. With less sound waiting, a late packet is more likely to cause a short gap. Late packets were not tested.

If `ffplay` itself stalls, sound stays late by about as long, because nothing in it skips ahead. With the old arguments, a 1 s pause left sound about 0.93 s later until the end of both 12 s runs.

### Difference between the players, December 25, 2026

Four 62 s runs of `scripts/check_player_delay.py` at commit `93301b0`, with 30 fps video, FFmpeg 8.0 and no added pause. Each run measured the two players one after the other. **The display, audio device and Bluetooth are not included.**

| Run | Median sound delay minus median video delay | Silent gaps after the first 2 s |
| --- | --- | --- |
| 1 | +2 ms | 0 ms |
| 2 | +7 ms | 10 ms |
| 3 | +3 ms | 7 ms |
| 4 | +7 ms | 6 ms |

The per-player figures were kept for only two of the video runs. Their medians were 46 and 45 ms. The median went from 46 ms in seconds 1 to 4 to 51 ms in the last 5 s of one, and from 44 to 45 ms in the other, so video did not fall behind in those two. They drew all but 11 and 23 of 1860 frames.

### Temporary probe with a real Mac, December 25, 2026

The probe is test code on the `m9/probe` branch, not in `main`. The sender was a Mac that reported `AirPlay/1015.8.1`. The receiver ran on the same Mac. Full notes are on [#21](https://github.com/zexianchoo/openplayd/issues/21).

| Run | Probe commit | Result |
| --- | --- | --- |
| 5 | `e873910` | The Mac paired, then stopped with an "unsupported" error before any `SETUP`. |
| 6 and 7 | not recorded | The Mac wanted a sender authentication method. It accepted bit 14 (FairPlay), 23, 26 or 51. The last three stopped at token or MFi checks that the probe could not answer. |
| Unnumbered | `b0338a9` | With bits 7, 14, 30, 40, 46 and 48, the Mac used `/fp-setup` and started a type 110 screen stream. It sent no `ekey`. In 15 seconds, 417 frames arrived and all of them authenticated. |
| 13 | `a7f4d56` | No picture was seen. A later offline check found that ffplay drew no frames when they had no timestamps. |
| 14 | `e7aa503` | **Picture shown.** 878 frames decrypted, with 1 IDR frame and 1 codec record. A 960x540 ffplay window showed the Mac's desktop, legible and in the right colours. |

What these runs do not show:

- **Motion or delay.** The screen was static in run 14. In a separate offline test, ffplay fell about 0.9 s behind after 300 frames. That test's cause was never confirmed, but [later runs](#video-player-catch-up-december-25-2026) found a likely one.
- **Sound, rotation, reconnect or long runs.** None were tested.
- **iPhone mirroring.** An iPhone connected to earlier probe versions but [never paired](../implement-m8-pairing/tasks.md#task-92). Whether it sends `ekey` is unknown.
- **`--mirror`.** The probe used its own copy of the decryption code. The run above tests `--mirror`.

This is not a T9 pass. Tasks 10.1 and 10.2 stay open. No supported sender, output, timing or teardown result is claimed. Keep #21 open pending acceptance.
