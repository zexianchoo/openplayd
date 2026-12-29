## ADDED Requirements

### Requirement: Measure before and after tuning
The receiver SHALL preserve media integrity, bounded admission and teardown under concurrent scraping.

#### Scenario: Expected behavior
- **WHEN** an optimization is proposed
- **THEN** repeat matched baseline and candidate runs and report the observed tradeoff and test conditions

#### Scenario: Refusal or regression
- **WHEN** a negative control is missed or outputs change unexpectedly
- **THEN** reject the result and investigate before claiming improvement

Verification: Run repeated loopback RTSP probes during scrapes and replay paired generated media to memory. Compare latencies, count deltas, known faults and final gauges. Record exact commands and separate unrun device checks.
