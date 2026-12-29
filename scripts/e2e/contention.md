# Loaded receiver probe and optimization priorities

The findings below describe the original build. See [T20](../../openspec/changes/tune-receiver-lifecycle/tasks.md) for the matched comparison and which changes were retained.

[Task 20.4](../../openspec/changes/expose-receiver-metrics/specs/receiver-performance/spec.md), partial baseline only. This measures an external POSIX CLI on IPv4 loopback, not the library, an upstream implementation, Apple playback or a physical sink. No credentials, discovery, multimedia tools or network services are needed. The separate `--receive` mode does **not** run alongside `--metrics` in the same process. The PCM results below cannot establish paired media performance under scraping.

## Reproduce

From the repository root, build a default debug executable in a worktree-local target. Use an offline Cargo cache populated for the selected revision.

```sh
cargo build --locked --offline -j1 --target-dir "$PWD/target" --bin openplayd
python3 -B -m scripts.e2e.contention --trials 6 > target/qa.jsonl
python3 -B -m unittest discover -s scripts/e2e -t .
```

Use a fresh output file for each revision. For independent regression checks:

```sh
python3 -B -m scripts.e2e.contention --case media --trials 6
python3 -B -m scripts.e2e.contention --case stop --trials 6
python3 -B -m scripts.e2e.contention --case load --trials 6
python3 -B -m scripts.e2e.contention --case capacity --trials 6
```

Use `--binary PATH` for a trusted local candidate. Add `--compare OTHER_PATH` to alternate two builds in each trial, requiring 16 rows instead of eight. Keep the compiler, profile, host and workload fixed. Compare the same probe on both builds. It checks the binary digest after each case, reverses condition order on even trials and emits JSON lines. Require successful exit and all eight rows per full trial. Discard incomplete runs as evidence of improvement, not the slow samples. A timing change is not acceptable if an oracle fails, counters drift, an admission or deadline limit changes, resources leak or CPU costs become disproportionate.

## Matched baseline

`86b967c3153a22eb82f3ab314d34c9db0d7961ff`, harness `b669d2b`, macOS 27.3 arm64, rustc 1.100.1, Python 3.14.6. Binary SHA-256 `881c409560960c5833edcc3a3b849fb403c7f252998a112f032c580b6b286449`. Six trials returned 48/48 rows. Busy shared host, one-minute load average 14.89 to 16.16 at case starts. No prior build comparison, host isolation or intentional extra load. Client times include Python scheduling and loopback. All numbers below are **observations, not budgets**.

Times in milliseconds. The center and tail columns are medians of six per-trial nearest-rank percentiles, not pooled percentiles. Max is the worst individual observation. At n=6 or 12 the trial p95 and p99 both equal that trial's max. CPU is median child user + system time per trial of the given condition, including startup and cleanup, excluding Python. The two rows for each load condition share the same CPU measurement.

| Condition | n/trial | p50 | p95 | p99 | Max | CPU ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Partial HTTP, OPTIONS | 128 | 0.5005 | 0.9505 | 1.4175 | 9.407 | 23.27 |
| Partial HTTP, GET | 128 | 0.151 | 0.7665 | 1.496 | 5.761 | |
| Partial RTSP, OPTIONS | 128 | 0.462 | 0.773 | 0.9435 | 2.046 | 20.98 |
| Partial RTSP, GET | 128 | 0.1335 | 0.6405 | 0.879 | 5.778 | |
| Both partial, OPTIONS | 128 | 0.500 | 0.906 | 1.1035 | 2.686 | 22.07 |
| Both partial, GET | 128 | 0.139 | 0.6065 | 0.8035 | 4.792 | |
| SIGINT through rebind, metrics off | 6 | 11.9545 | 12.2995 | 12.2995 | 19.474 | 29.41 |
| Same, metrics on | 6 | 21.0235 | 21.3375 | 21.3375 | 23.300 | 28.70 |
| Same, metrics on and partial HTTP | 6 | 21.1505 | 21.643 | 21.643 | 22.327 | 30.86 |
| L16 resume ACK to all bytes read | 12 | 0.0835 | 0.789 | 0.789 | 5.750 | 10.03 |
| L16 TEARDOWN to ACK | 12 | 0.1395 | 0.809 | 0.809 | 2.035 | |
| L16 ACK to EOF, immediate teardown | 6 | 11.013 | 12.0345 | 12.0345 | 12.133 | |
| L16 ACK to EOF, 5 ms pre-teardown sleep | 6 | 5.022 | 6.2065 | 6.2065 | 6.691 | |

## Ranked actions

1. **Wake the publication supervisor on completion** (`src/receiver.rs`, `Control::publish`). The 10 ms `idle()` wait can retain the cancellation socket clone after the worker finishes. Output is already complete and the ACK is fast. Moving TEARDOWN later by requesting a 5 ms sleep nearly halves the residual wait to EOF. That phase sensitivity supports supervisor polling, not a fixed reply or PCM cost. Signal completion from the scoped worker, including panic paths, wake the supervisor and join before returning. Keep cancellation wakeups, socket shutdown, sink cancellation and error propagation. Do not just drop the clone early and leave the next publisher waiting. Recheck `media` for both phases and compare total CPU.
2. **Wake the exporter on drop** (`src/telemetry/http.rs`, `Exporter::drop`, `wait_for_work`). Enabling the exporter added about 9 ms to median stop in this phase. A partial client added only about 0.13 ms over enabled without a stall. The Unix 20 ms poll cannot see the stop channel until it returns. Include a private shutdown descriptor in the poll set and signal it before joining. Keep the client cap, bounded accept batch and absolute read/write deadlines, polling no later than the next expiry. Avoid shorter periodic sleeps. Compare `stop` on vs partial vs off, and repeat `capacity` and `load`.
3. **Wake the listener separately** (`src/receiver.rs`, `Listener::wait_for_input`, `Running::shutdown_timeout`). The metrics-off residual fits the separate 10 ms listener poll plus join observation. This is a source-backed hypothesis, not an isolated measurement of join cost. Signal a pollable cancellation source on stop, preserve interface checks and bounded joining. Check `stop` off first. The listener and exporter polls can overlap, so their potential savings are not additive.
4. **Do not tune admission or relax limits based on the prior outlier.** Across 2,304 timed OPTIONS and 2,304 timed GETs, the largest OPTIONS took 9.407 ms. No reproduced 33 ms event or visible wait for the partial header deadline. Neither excludes rare scheduling outliers. The earlier roughly 0.25 ms single-stream baseline is not a matched comparison. Require repeated matched `load` and `capacity` evidence before considering changes to worker creation or the scraper loop.

## Integrity and failure controls

- **Load:** Four synchronized clients each open 32 fresh OPTIONS connections alongside 128 sequential fresh scrapes. Time includes connect through response and EOF. Hold an incomplete HTTP header, RTSP header or both, then finish each and require success. At least one GET must observe an intermediate admission count (observed 8 to 38 per trial). Verify status, CSeq, monotonically increasing totals, probe marker exclusion, 128 or 129 admissions, no refusals and drained gauges.
- **Capacity:** With an incomplete scrape, 32 idle RTSP peers filled capacity. The 33rd closed and incremented rejections exactly once. All six trials drained to zero and admitted a fresh OPTIONS (median 0.272 ms, max 0.310 ms). Incomplete GET to observed EOF: median 761.592 ms, range 756.142 to 768.758 ms, consistent with the 750 ms limit plus polling and scheduling. A wrong HTTP path returned 4xx without reflecting the marker or exposing metrics. Median CPU 11.04 ms.
- **Stop:** One peer receives an OPTIONS response and sends a second incomplete header. With metrics enabled, perform a successful scrape first, optionally leaving another HTTP request incomplete. Measure SIGINT through exit zero and simultaneous bind/listen on all original ports with `SO_REUSEADDR`. Use a blocking wait in a helper thread with a three-second outer timeout, not timed process polling in the measured path. The 108 stop-case processes all exited successfully, their ports rebound and pending peers closed without replies.
- **Media:** Twelve successive clear L16 publishers per daemon, eight interleaved packets each, sequence wrap and PAUSE/FLUSH/RECORD halfway. Read the complete 4,096 bytes before requesting TEARDOWN. Require the ACK and EOF separately. All 73,728 stereo frames across 72 sessions matched the transmitted bytes. On session six of each trial the second half was replaced with zeros. The clean comparison detected the first difference at zero-based frame 512 every time, followed by six clean sessions. This is recovery of synthetic output to a pipe, not measured playout.
