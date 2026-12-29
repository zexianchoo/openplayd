# Receiver metrics and Prometheus

## Collection

Attach a cloneable `Metrics` handle to a public receiver. Use bounded atomic counters, not events or per-request storage. Reads do not reset the counters. Snapshots during activity are point samples, not transactions. Count connection admissions, capacity refusals, current connections, pairing outcomes, media starts, ends and active sessions, video submissions and drops, output PCM samples and elapsed uptime. Keep zeros visible. Label only by closed route or outcome enums. A submitted frame is not proof of physical presentation; count drops only where observed. No identifiers, network addresses, user-supplied values, media titles, timestamps of activity, PINs, credentials, URLs, or payloads. No outbound reporting, history or disk persistence.

## Export and lifecycle

`openplayd --metrics 127.0.0.1:9797 --port 0` opts in. Use the same prefix before native modes; do not expose metrics on the RTSP listener. Accept only `127.0.0.1` or `[::1]`. Port zero requests an assigned port. Local users can read aggregates; this is not a public or authenticated HTTP service. Serve GET /metrics as [Prometheus text 0.0.4](https://prometheus.io/docs/instrumenting/exposition_formats/), with HELP, TYPE and final newline. Cap headers at 4096 bytes, allow eight clients and give reads and writes separate 750 ms budgets. Reject unsupported input without reflecting it. Never block the receiver on a slow scrape. Release the endpoint on every exit, including failed startup.

## Measurement

Use identical generated fixtures and builds on the same host. Capture counts before, during and after sessions, client-observed latency distributions and CPU or idle-wakeup tradeoffs. Include a faulty stream or refused connection and a slow scrape. Do not trade correctness, resource limits or responsiveness to stop for a better median. Distinguish local synthetic E2E from upstream, physical sender and display qualification.

M19 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 20](../migrate-uxplay-to-rust/tasks.md) · [T19](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)
