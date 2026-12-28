## Scope

Use [the pinned release](../migrate-uxplay-to-rust/reference.md) as the behavioral reference and the [M7 evidence rules](../implement-m7-release/specs/compatibility-matrix/spec.md) for each receiver build. Preserve the stronger applicable threshold when a feature has its own gate. Current end-to-end coverage is partial. See the [runbook](runbook.md) for commands, proposed additions, measurements and unsupported routes.

## Library first

Expose configuration validation, explicit start, effective capabilities, typed session outcomes and bounded shutdown through the public crate. A caller selects identity provider, clock, storage, endpoints and sinks. Do not require process-global signal handling, environment mutation, a terminal or a particular renderer just to construct the receiver. Let the CLI translate operator policy and process signals. A private operator challenge callback replaces any need for an embedding caller to read stdout. Keep secrets out of generic events.

Build one fixture as a separate Cargo package using only a path dependency with public features. The independent executable test launches the actual candidate binary with explicit settings, controlled input and isolated output. A test-only wrapper calling internal handlers is not a CLI run. Validate both entry points through an external sender, not by calling private reducers. Test invalid configuration, concurrent instances, backpressure, shutdown and immediate rebind.

## Evidence boundaries

Use generated frame IDs, distinct audible markers captured in memory, stream counters, a second decoder and independent event timing. Never use the component's own reported playhead as proof that media moved. Keep these evidence classes separate:

1. Unit and simulated contracts, including an in-memory decoder or mock registrar.
2. Integrated headless paths, with exact omitted boundaries named (e.g. no physical sink).
3. Unmodified upstream comparison on matched settings.
4. Independent device and physical output measurement.

A successful upper tier does not excuse a lower-tier regression. A scripted reference comparison cannot validate a physical sender. Unsupported capabilities remain unadvertised. Controlled fault injection belongs only to owned local fixtures or an isolated authorized test network.

## Failure and rollback

Pin build identity before running. Keep the original failure, timing and first mismatch even when a retest passes. Invalidate results affected by sleep or incomplete instrumentation. Require both negative and positive controls to pass before accepting timings. Abort on unwanted output, lost authorization or resource leakage. Restore previous service, outputs and settings after a physical trial and verify that they work. Do not enable physical tests by default.
