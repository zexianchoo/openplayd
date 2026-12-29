## M20 Receiver lifecycle performance

M20 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 21](../migrate-uxplay-to-rust/tasks.md) · [T20](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [ ] 21.1 [Finish a publication without an idle tick](specs/ingress-completion/spec.md)
- [ ] 21.2 [Wake idle receiver admission on stop](specs/receiver-stop-wake/spec.md)
- [ ] 21.3 [Wake the metrics endpoint on drop](specs/exporter-stop-wake/spec.md)
- [ ] 21.4 [Rank measured issues and recheck each fix](specs/receiver-contention/spec.md)

## Initial findings

December 29, 2026 UTC, macOS arm64 debug, preliminary measurements on `69aaefb`. Prioritize recurring session cost over a one-time exit delay.

1. L16 TEARDOWN to EOF: run medians 11.580, 11.394 and 11.865 ms over 40 sequential publications each. All 120 stereo markers matched. The supervisor retains the cancel socket until it sees worker completion.
2. Exporter shutdown: 17.532 ms median SIGINT to process completion with metrics, versus 7.501 ms without, alternating 16 starts each. Both ports rebound. Test the poll timeout separately from scheduling overhead.
3. Receiver stop: the same plain process still waits on the listener. Check idle and partial connections independently.
4. T19 recorded one 33.503 ms p99 under host load. Investigate contention before treating that outlier as a defect.

These are hypotheses for matched comparison, not acceptance results.
