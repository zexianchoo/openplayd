# Local continuity harness

Covers tasks 2.1 to 2.4 and the local half of 3.1. It plays generated clips, seeks, starves and
breaks them, and judges the pictures and sound that come out. Each picture carries its clip and
frame number and each moment of sound its own pitch, so the player's position, state and command
replies are never accepted as progress.

## What each route proves

| Route | Command | Evidence for |
| --- | --- | --- |
| Self-test | `python3 scripts/check_continuity.py --self-test` | Markers, detector and fault origin. No player. Runs in CI |
| Reference | `python3 scripts/check_continuity.py --player chrome` | The harness itself, against silent headless Chrome |
| Receiver | `python3 scripts/check_continuity.py` | openplayd with a simulated paired sender on loopback, not an Apple device |
| YouTube | `python3 scripts/check_youtube_playback.py` | YouTube's own web player. No AirPlay and no openplayd |
| iPhone and Dell | [Device procedure](../qualify-youtube-playback/specs/youtube-device/spec.md) | Physical acceptance. Nothing here replaces it |

`tests/continuity.rs` joins the receiver to the provider crate's sender over loopback TCP, with PIN
pairing and encryption. The receiver fetches and decodes from the origin itself. Its two outputs
report every picture and sound instead of showing them, so `ffplay`, a display and speakers are not
covered. The script builds the driver itself. By itself the driver tests nothing.

Sound is timed as a speaker would play it: after everything before it, and never before the receiver
delivered it. If the receiver delivers nothing for a moment, the speaker runs out and later sound
counts as late.

In a tree without the direct receiver this route prints `BLOCKED` and exits with 2.

Every route needs Python 3.10 or later. macOS ships 3.9 as `/usr/bin/python3`, which fails. The
routes other than the self-test need FFmpeg with libx264. Reference and YouTube also need Google
Chrome and Python Playwright. `--formats mp4|hls`, `--cases NAME` and `--runs N` narrow or
repeat a run. Nothing opens a window, makes a sound, is advertised or, except for YouTube,
leaves loopback. The YouTube check is manual, anonymous, saves nothing and refuses to run in CI.
It exits with 2 and prints `BLOCKED` if YouTube refuses the last seek, far beyond the buffer.

CI runs the self-test on all three systems, and `plant-repeat` and `failed-replacement` against the
receiver on Linux in both formats. The whole matrix does not fit into that job's ten minutes.

Run it on a quiet machine and run one instance at a time. A result taken while the load exceeds
the number of cores is marked `BUSY MACHINE`: a starved player freezes for real, so neither a
failure nor its timing says anything about the player.

Keep the computer awake, with a laptop open or on power. A case during which it slept is reported as
`INVALID` and repeated up to five times, then counts as `NO RESULT`.

## Limits

| Check | Limit |
| --- | --- |
| First picture and sound at the target of a settled seek | 3 s after the request, within 1 s of media time |
| Longest gap in either output while playing | 2 s |
| Progress after a seek where content remains | 5 s |
| Sound against picture | 150 ms |
| Playing again after the input is healthy | 5 s |
| Explicit failure when no byte ever arrives | 15 s |
| Stop | 2 s. One second later no output, no open outputs, and no more threads or child processes than before the first clip |

## Cases

Both formats are 120 s of H.264 and AAC at 25 pictures per second. HLS uses 2 s segments, and one variant uses 6 s segments.

| Cases | Requirement |
| --- | --- |
| `control-healthy`, `control-pause` | Healthy play and an intentional pause pass. The first also needs the receiver's threads and FFmpeg to be visible during playback, so that finding none after a stop means something |
| `plant-repeat`, `plant-gap`, `plant-seek` | A picture that repeats or stops while sound goes on is found, also after a seek |
| `plant-silence` | Sound that stops while the picture goes on is found |
| `journey` | Forward, backward, four seeks within 14 s, scrubbing, paused and near-end seeks, the end, next clip |
| `delay`, `drop`, `missing-once`, `stall-4s`, `throttle` | Recovery from a late, cut, refused, stalled or slow input. `throttle` measures how long pictures are missing |
| `slow`, `slow-6s-segments` | 35 s at 0.7 of the clip's bit rate, longer than any time limit of the player. Pauses are fine. Giving up, or no picture at all, is a failure because data keeps arriving. The second case is HLS only |
| `run-dry` | The server goes silent twice during playback, without a seek, until no picture is left. Counts rebuffers |
| `seek-while-starved`, `pause-while-starved`, `stop-while-starved` | The last request wins during a stall. Stop, then reconnect |
| `trickle-back`, `trickle-seeks` | A reply that delivers one byte at a time. Seek away and back, or 20 seeks before the input heals |
| `failed-replacement` | The next clip fails, the old one must not keep playing, then go back and seek |
| `dead-origin` | A permanent stall ends in an explicit failure |

A `plant` case passes only if the detector reports that fault and no other.
