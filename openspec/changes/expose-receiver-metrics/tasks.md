## M19 Receiver metrics and Prometheus

M19 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 20](../migrate-uxplay-to-rust/tasks.md) · [T19](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 20.1 [Collect bounded in-process measurements](specs/receiver-telemetry/spec.md)
- [x] 20.2 [Expose a bounded local scraper](specs/prometheus-loopback/spec.md)
- [x] 20.3 [Bind metrics to the receiver lifetime](specs/metrics-cli/spec.md)
- [x] 20.4 [Measure before and after tuning](specs/receiver-performance/spec.md)

## Evidence

2026-12-29 UTC · macOS arm64, Rust 1.100.1, FFmpeg 8.0, default debug binaries for control timing. Local and simulated results only.

- **20.1** `cargo test --locked --features direct --test telemetry` passed four public tests: separate receivers, saturation/refusal, schema and pairing failure. `cargo test --locked --features direct --lib telemetry` checked live observations, success-only PCM, frame retry vs loss and release on failure. An OPTIONS request is not a pairing attempt.
- **20.2** `cargo test --locked --lib telemetry::http` passed six tests. Header fragmentation, invalid bodies/paths, eight occupied slots, blocked clients, bounded expiry and drop were exercised with actual local sockets. This tests the wire format and local pull path, not a running Prometheus installation.
- **20.3** The CLI regression initially failed because no metrics listener was announced. `cargo test --locked --test metrics_cli` covers the live RTSP → HTTP counter transition, default-off behavior, invalid flags, both bind failures, shutdown and same-port reuse.
- **20.4** `cargo test --locked --features direct --test direct telemetry_tracks_paired_playback_through_stop -- --nocapture` used a generated MP4 and provider sender through public receiver admission. The first recorded run matched 18 submitted frames and 56,006 individual PCM channel samples at the in-memory sinks, zero reported drops, one direct interval ended, and no live connections or direct sessions after shutdown. Counts vary with stop time; the comparison is exact for each run. `python3 -B -m scripts.e2e.sender` passed all 16 CLI and independent consumer cases, including silence, repeat, gap, disabled-route and rebind controls. These clear ingress cases do not scrape the native media path.

Local test suites: default 182 passed, `discovery,pairing` 232 and `discovery,mirroring` 346 (two ignored in each). The `direct` run passed 432 with four ignored and two CLI failures while another feature set replaced the executable in the same target. Both cases passed when rebuilt in isolation: `rejects_incomplete_and_unsafe_options_without_revealing_input` and `music_cli_requires_explicit_sound_and_a_terminal_before_any_listener`. The isolated 63-case recheck included both and repeated the paired counter check. Run feature builds sequentially or in separate target directories.

### Matched local measurements

After the first measurements, Unix listeners started waiting for socket readiness rather than the next timer tick. Completed workers now release their own control socket instead of waiting for the supervisor to reap it. The original bounded connection limit and deadlines remain. Other platforms retain the timed listener wait.

Use [the T19 driver](../../../scripts/e2e/README.md#metrics-and-response-time-204) with `cargo build --locked --bin openplayd` at `3f66abe` (A) and `69aaefb` (B). Each process received 100 OPTIONS connections and 100 concurrent-series scrapes plus a partial client and a rejected path. The values below are the medians of three per-run percentiles in milliseconds, not pooled percentiles. All children checked exact final counts, no capacity rejections or active connections, and clean exit. Child CPU is user plus system time for the whole run, not a utilization percentage.

| Series and metric | A p50 / p95 | B p50 / p95 |
| --- | ---: | ---: |
| BAABBA · OPTIONS through EOF | 23.897 / 25.132 | 0.252 / 0.725 |
| BAABBA · HTTP through EOF | 23.907 / 25.171 | 0.239 / 0.537 |
| ABBAAB · RTSP status line | 13.206 / 21.900 | 0.416 / 2.348 |
| ABBAAB · OPTIONS through EOF | 25.359 / 32.178 | 0.453 / 2.457 |
| ABBAAB · HTTP through EOF | 25.668 / 34.452 | 0.455 / 1.935 |

Median child CPU in the first series fell from 36.34 to 20.67 ms. The second series added a status-line timer under concurrent host load; median CPU changed from 51.44 to 20.40 ms. One candidate run had a 33.503 ms p99 through EOF. These are short control-path measurements, not a tail-latency guarantee or evidence of faster display, sound, pairing, discovery or video startup. No physical output, LAN, Windows timing, sustained soak or power measurements were performed.
