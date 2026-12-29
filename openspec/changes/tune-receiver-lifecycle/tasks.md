## M20 Receiver lifecycle performance

M20 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 21](../migrate-uxplay-to-rust/tasks.md) · [T20](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [x] 21.1 [Finish a publication without an idle tick](specs/ingress-completion/spec.md)
- [x] 21.2 [Wake idle receiver admission on stop](specs/receiver-stop-wake/spec.md)
- [x] 21.3 [Wake the metrics endpoint on drop](specs/exporter-stop-wake/spec.md)
- [x] 21.4 [Rank measured issues and recheck each fix](specs/receiver-contention/spec.md)

## Initial findings

December 29, 2026 UTC, macOS arm64 debug, preliminary measurements on `69aaefb`. Prioritize recurring session cost over a one-time exit delay.

1. L16 TEARDOWN to EOF: run medians 11.580, 11.394 and 11.865 ms over 40 sequential publications each. All 120 stereo markers matched. The supervisor retains the cancel socket until it sees worker completion.
2. Exporter shutdown: 17.532 ms median SIGINT to process completion with metrics, versus 7.501 ms without, alternating 16 starts each. Both ports rebound. Test the poll timeout separately from scheduling overhead.
3. Receiver stop: the same plain process still waits on the listener. Check idle and partial connections independently.
4. T19 recorded one 33.503 ms p99 under host load. Investigate contention before treating that outlier as a defect.

## Matched comparison and retained changes

On December 29, 2026 UTC the [independent baseline](../../../scripts/e2e/contention.md) reproduced all three waits. The following separate comparison used macOS arm64, default debug builds, Rust 1.100.1, one-minute load average 7.53–8.37. Use the current harness, not the one in the old build. In separate checkouts run `cargo build --locked --offline -j1 --bin openplayd` at `7c6245a` (A) and `be3e8c7` (B). Copy each executable, then run:

```sh
python3 -B -m scripts.e2e.contention --binary ./A --compare ./B --trials 4
python3 -B -m scripts.e2e.contention --binary ./A --compare ./B --trials 10 --case load
```

A SHA-256 `fb3e28e39086bd32a09c4e86a01a9e43d4d0152951be5c0a2196636e51b4966c`, B `45af8d53545a076221fa3bfea57823b37541650ef80e499b5c55d254dd9a38ae`. 64/64 full comparison rows and 60/60 additional load rows passed. Medians of four per-trial percentiles below, in ms. Six samples per trial per row, so p95 is the within-trial maximum. Each stop includes a partial RTSP peer, process exit and successful port reuse.

| Observation | A p50 / p95 | B p50 / p95 |
| --- | ---: | ---: |
| L16 teardown ACK to EOF | 10.400 / 11.930 | 0.016 / 0.033 |
| Same after 5 ms phase shift | 5.316 / 6.452 | 0.023 / 0.048 |
| SIGINT, metrics off | 11.814 / 12.422 | 1.759 / 1.894 |
| SIGINT, metrics on | 21.022 / 21.335 | 1.823 / 1.964 |
| SIGINT, incomplete scrape | 21.004 / 21.655 | 1.854 / 2.156 |

- **21.1** Retain the worker completion notification after flush. Bounded polling still covers a panic; joining still decides the outcome. Both builds delivered all 49,152 stereo frames per build and caught planted silence at frame 512 four times each. Per-trial media child CPU changed from 9.61 to 7.98 ms. The separate 100-session synthetic soak kept all markers. Five independent consumer tests passed, including sink error, panic, cancellation and retry after timeout.
- **21.2–3** Retain private Unix socket-pair wakeups (two descriptors per receiver and two more per enabled exporter). The receiver keeps its existing periodic checks. The exporter blocks when idle and polls to the next deadline when busy. Incomplete scrape expiry on B was 750.867–751.617 ms. CPU for six stops per trial with metrics off changed from 24.29 to 25.14 ms; with metrics on, 31.19 to 27.82 ms. No claim of universal CPU savings.
- **21.4** The 33rd control peer was refused once at capacity, then fresh admission succeeded. Gauges drained and invalid paths did not leak data. With both partial peers, OPTIONS-through-EOF p95 changed from 0.688 to 0.712 ms and child CPU from 19.05 to 20.46 ms. Ten extra matched trials (load 6.28) reversed the direction: 0.679 to 0.611 ms and 19.01 to 18.06 ms. Other variants were mixed. Retain the admission policy; no general throughput or p99 improvement established.

Additional B checks: default 185 passed, two ignored; strict Clippy default and direct; 24 Python checks; [external sender](../../../scripts/e2e/README.md#short-external-sender-check-162) 16/16 with same-port reuse. The paired T19 MP4 test again matched 18 frames and 56,006 PCM channel samples with zero reported drops. No device, display, speaker, Windows timing or stable-release qualification is implied.
