## Why

Make connection failures, media throughput and drops observable locally without storing sender or content details.

## What Changes

Add receiver-scoped counters, a public snapshot and a pull-only Prometheus endpoint. Compare repeatable runs before and after tuning.

## Capabilities

### New Capabilities
- `receiver-telemetry`: Collect bounded in-process measurements.
- `prometheus-loopback`: Expose a bounded local scraper.
- `metrics-cli`: Bind metrics to the receiver lifetime.
- `receiver-performance`: Measure before and after tuning.

## Impact

M19 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 20](../migrate-uxplay-to-rust/tasks.md) · [T19](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). See [design](design.md) for constraints and rollout.
