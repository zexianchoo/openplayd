## Why

The first T19 tuning removed timer delays on new requests. Local PCM turnover and stopping the process still show timer-sized delays. These are separate from frame rate or AirPlay latency.

## What Changes

Wake the publication supervisor on completion and Unix listeners on stop. Retain existing admission, deadlines, error reporting and device defaults. Record and retest measured bottlenecks under contention.

## Capabilities

### New Capabilities
- `ingress-completion`: Finish a publication without an idle tick.
- `receiver-stop-wake`: Wake idle receiver admission on stop.
- `exporter-stop-wake`: Wake the metrics endpoint on drop.
- `receiver-contention`: Rank measured issues and recheck each fix.

## Impact

M20 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 21](../migrate-uxplay-to-rust/tasks.md) · [T20](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). Affects the Rust library, CLI and offline tests only. No changes to flags, pairing, media formats or required services.
