## Why

M11 proposes a single receiver configuration and admission policy for public Rust callers and the standalone CLI. A sender should discover the intended instance and encounter the access rules that instance actually enforces.

## What Changes

- Resolve startup options without starting a receiver for information requests.
- Give each receiver its own name, device identity, ports and discovery lifetime.
- Distinguish password challenges from PIN enrollment and apply sender filters to returning peers too.

## Capabilities

### New Capabilities

- `receiver-startup`: configuration sources, information and diagnostics.
- `receiver-identity-ports`: names, device IDs and concurrent listeners.
- `receiver-discovery-paths`: AirPlay and RAOP records plus optional BLE beacon handoff.
- `receiver-admission`: sender filters, passwords and registration policy.

## Impact

Related: [#1](https://github.com/zexianchoo/openplayd/issues/1), [#3](https://github.com/zexianchoo/openplayd/issues/3), [#20](https://github.com/zexianchoo/openplayd/issues/20), [#4](https://github.com/zexianchoo/openplayd/issues/4). Extends M2 discovery and M8 pairing, depends on M10 for durable trust. No change to default loopback scope. [M11 tasks](tasks.md) require [T11](../migrate-uxplay-to-rust/testing.md#acceptance-matrix).
