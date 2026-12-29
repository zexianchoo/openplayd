# Paired loopback streaming observations

**14/14 streaming cases and 2/2 separate mirror checks passed.** Both planted failures were detected in both formats. A short MP4 picture gap and longer HLS audio marker intervals merit separate interpretation below.

Tested `1e1457ee76e06ce6ca956124d5bc71d231a22cb2` on macOS arm64 with the default Cargo test profile, Python 3.14.6 and FFmpeg 8.0. The `direct` continuity driver SHA-256 was `fb03e512719d817c6d55f8ff94e26abf38a5545c5787754f9510662083778fa4`. This is a local [continuity harness](../../openspec/changes/implement-direct-airplay-playback/harness.md) observation, not a previous-build comparison, certification, LAN or physical playback result.

A simulated paired sender issued encrypted playback commands. The receiver fetched generated H.264/AAC MP4 and two-second-segment HLS VOD from a fault-controlled loopback origin. FFmpeg output went to memory: 320×180 at 25 fps with a clip/frame marker in each picture and a pitch sweep in 44.1 kHz PCM. No screen, speaker, browser, announcement or external media was used.

## Reading the measurements

- All timings are milliseconds unless noted. First picture is from the play or seek command to a decoded marker near the target, not to an acknowledgement. For recovery the clock starts when input is restored. Audio uses the center of a 40 ms decoded window on a simulated speaker clock that queues early samples and accounts for underruns. A 20 ms later first audio reading is not, by itself, a 20 ms sync error.
- Offset is picture media time minus interpolated audio media time, positive for late audio. The detector skips the initial half second and reports the median and the signed largest absolute 13-picture moving median, not the largest instantaneous error. A gap measures lack of advancing markers, not a dropped-packet count.
- The load column is the one-minute average sampled at case end, not a measure of utilization throughout. Above eight on this eight-core host, the harness flags timings as unreliable. Keep those observations visible but do not use them for performance claims.

## Output observations

One serial run of each case in each format. `V/A` counts readable picture and pitch markers across the case, not necessarily unique or advancing. On planted cases, success means the **expected fault was found**. The repeat and silence span media seconds 8 through 16. Starvation was injected at the origin, not simulated by pausing output.

| Format / case | V/A | Load | Observation |
| --- | ---: | ---: | --- |
| MP4 healthy | 497/497 | 6.82 | First picture/audio 156.2/176.4. Longest gaps 45.0/40.0. Median/worst offset −4.0/−4.7. |
| MP4 repeat | 447/447 | 6.22 | Picture frozen for 8.08 s, audio advancing. |
| MP4 silence | 446/245 | 6.54 | Audio stopped for 8.08 s, picture advancing. |
| MP4 4 s stall | 409/409 | 9.31 | 60 s picture/audio after release in 29.8/50.3, worst offset −4.4. |
| MP4 seek while starved | 409/409 | 7.88 | 60 s superseded by 90 s. New picture/audio after release in 24.3/44.5, worst offset −4.7. |
| MP4 stop while starved | 313/313 | 7.66 | Stop reply 6.5. Reconnect first picture/audio 338.0/358.3. |
| MP4 journey | 1,672/1,670 | 11.67 | 75.83 s run. Longest settled gaps 81.8/88.2. Worst offset +10.2. |
| HLS healthy | 497/496 | 9.60 | First picture/audio 159.8/220.1. Longest gaps 44.8/40.0. Median/worst offset −21.0/−21.5. |
| HLS repeat | 446/445 | 9.04 | Picture frozen for 8.08 s, audio advancing. |
| HLS silence | 446/243 | 7.83 | Audio stopped for 8.12 s, picture advancing. |
| HLS 4 s stall | 405/404 | 6.62 | 60 s picture/audio after release in 22.4/42.7, worst offset −5.6. |
| HLS seek while starved | 409/408 | 6.46 | 60 s superseded by 90 s. New picture/audio after release in 26.3/46.9, worst offset −5.1. |
| HLS stop while starved | 318/316 | 6.05 | Stop reply 5.3. Reconnect first picture/audio 158.0/218.2. |
| HLS journey | 1,671/1,667 | 5.71 | 75.80 s run. Longest settled gaps 53.1/160.0. Worst offset −23.2. |

**A picture gap below the failure threshold.** In the MP4 stop case, *before* the induced stall, the longest video progress gap was 122.0 ms (about three nominal frame intervals), audio gap 90.7 ms, and median/worst offset +51.7/+55.1 ms. After reconnect those offsets returned to −4.2/−5.0 ms. This is worth checking on an idle host. A 2 s freeze limit and 150 ms sync limit do not catch this size of disturbance. These measurements do not isolate scheduler delay from receiver behavior.

## Seek and teardown checks

The journey moves forward and backward, scrubs seven times at roughly 100 ms intervals before settling at 75 s, seeks twice while paused, resumes, seeks near the end and opens clip B. The stop checks require an acknowledgement within two seconds, no marker output in the second half of a one-second wait, all output handles closed and no extra workers or child processes relative to idle. Stop timings are the reply alone, not the cleanup observation window.

First matching picture after each settled request, in journey order:

| Target (s) | Open A | 60 | 38 | 70 | 30 | 90 | 50 | Scrub to 75 | Resume 100 | 117 | Open B | B 40 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| MP4 | 160.4 | 94.7 | 77.5 | 104.5 | 81.6 | 86.2 | 91.8 | 81.6 | 0.5 | 105.6 | 297.3 | 86.0 |
| HLS | 173.7 | 94.4 | 88.3 | 279.8 | 131.0 | 81.5 | 108.2 | 93.7 | 0.7 | 98.3 | 153.3 | 87.6 |

Every first picture matched the target exactly except resuming from the already displayed paused target, where both showed 100.040 s. The sub-millisecond resume is not a cold seek. Both stalled-seek cases withheld 60 s, accepted the superseding 90 s command and produced 90.000 s after release. No unexpected freeze, stale post-target output or cleanup failure was reported. The short near-end interval does not get a sync estimate.

## Isolating timing effects

**The HLS 160 ms audio progress gap was not 160 ms of silence.** It recurred at the 90 s target in the journey, the stalled seek and a separate stalled-seek repeat. In the repeat (load 9.34/8, timing unreliable), consecutive readable pitch markers were at most 40 ms apart. There were 240 readings but only 237 counted as advancing. The first pitch estimates were 90.133, 90.061, 90.100, 90.141 and 90.182 s. The detector requires more than 20 ms beyond the previous high, so that first high estimate delayed counted progress. This distinguishes marker progression from actual missing sound, not whether a splice is audible.

**Short-window drift.** Repeated `control-healthy` once per format with the same driver. Compare median offsets from seconds 1–5 and 15–19 after play. Picture intervals use consecutive readable markers in seconds 1–19, nearest-rank p99, 449 intervals per format. Both checks passed. The HLS run contained two intervals over two frame periods. A change between these windows is not a long-term drift rate.

| Format | Load | First picture | Early / late offset | Change | Picture interval median / p99 / max | Over 80 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| MP4 | 6.09 | 144.9 | −3.93 / −4.15 | −0.22 | 40.01 / 44.84 / 59.92 | 0 |
| HLS | 5.03 | 149.8 | −20.86 / −11.06 | +9.79 | 39.99 / 44.82 / 86.65 | 2 |

**HLS startup offset.** As a separate control, generate 12 s of clip A with `fixtures.build(..., 'a', seconds=12)`. Decode each file locally using FFmpeg `fps=25:start_time=0,format=yuv420p` and `aresample=44100:async=1:first_pts=0`. Apply `detector.offset` from 1 to 11 s to picture markers at `n/25` and pitch readings at their sample times, with no receiver or real-time scheduling. MP4 yielded 300 pictures beginning at media times 0, 0.04, 0.08 s and median offset +0.03 ms. HLS yielded 301 beginning at 0, 0, 0.04 s and median −16.76 ms. That reproduces nearly all the healthy HLS vs MP4 offset difference without receiver scheduling. Do not infer accumulating drift or apply a global compensation from this difference.

## Paired mirror, separate from direct playback

Two selected `native` tests passed serially at load 5.58. The memory sink checked sample values against decoded synthetic AAC-ELD tones alone, alongside video and added later. The real-time test sends 36 synthetic picture packets and requires all 90 audio frames per condition. With sync packets, median audio arrival relative to the **scheduled** picture was +5.18 ms at 20 ms picture delay and +4.96 ms at 120 ms. The no-sync control was −136.35 ms at 20 ms delay. All passed on their first attempt. This checks timing against a synthetic schedule, not decoded mirror pictures or a display clock.

```sh
cargo test --locked --offline -j1 --features direct --test native -- --exact mirroring::sound_comes_out_with_the_picture_from_the_same_moment mirroring::plays_sound_alone_with_video_or_added_later --nocapture --test-threads=1
```

## Reproduction

Use a clean checkout of the tested revision, a local warm target with cached dependencies and a single run at a time. The harness's normal `build()` passes `-j2`. Instead, build the same driver with `-j1` and pass it to the unchanged `check_continuity.run`. The following reproduces the case checks and their built-in summary without changing tracked files. Run the commands serially on a quiet host.

```sh
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$PWD/target" CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1
cargo test --locked --offline -j1 --features direct --test continuity --no-run --message-format=json > target/continuity-build.jsonl
python3 -B -u - <<'PY'
import argparse, json, sys, tempfile
sys.path.insert(0, 'scripts')
import check_continuity as check
from continuity.receiver import Receiver
with open('target/continuity-build.jsonl') as lines:
    program = next(m['executable'] for line in lines if line.startswith('{')
                   and (m := json.loads(line)).get('target', {}).get('name') == 'continuity'
                   and m.get('executable'))
cases = ('control-healthy plant-repeat plant-silence stall-4s '
         'seek-while-starved stop-while-starved journey').split()
options = argparse.Namespace(formats=['mp4', 'hls'], cases=cases, runs=1)
with tempfile.TemporaryDirectory() as folder:
    wrong = check.run(options, folder, lambda origin: Receiver(program, origin))
raise SystemExit(int(bool(wrong)))
PY
```

The measurement run also used a scratch-only Python monitoring callback to read existing `Case.settled` results and `detector.first_at` media positions, count `Trace.video` and `Trace.audio` entries at `report`, and time `Receiver.stop` return relative to its request. None of these observations changes the case decisions, timeouts or inputs.
