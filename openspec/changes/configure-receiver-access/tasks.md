## 12. M11 receiver configuration and access

[Parent tasks](../migrate-uxplay-to-rust/tasks.md) · [T11](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Related issues](proposal.md#impact)

- [ ] 12.1 [Receiver startup](specs/receiver-startup/spec.md): resolve files and arguments, check information exits and safe diagnostics.
- [ ] 12.2 [Receiver identity and ports](specs/receiver-identity-ports/spec.md): exercise name and ID selection, port expansion and concurrent receivers.
- [ ] 12.3 [Receiver discovery paths](specs/receiver-discovery-paths/spec.md): qualify both DNS-SD services, BLE handoff, loss and withdrawal using 12.2 endpoints.
- [ ] 12.4 [Receiver admission](specs/receiver-admission/spec.md): enforce device lists and credential modes, then verify return and revocation with M10 11.1.

## T11 evidence required

Start with failing offline cases. Compare an independent Rust caller and the standalone CLI for shared behavior. Check process-only options separately. Follow the [comparison protocol](../migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned) against unmodified v1.73.7. Record revisions, platform, features, providers, sanitized steps, expected and observed counts, differences and blockers per task. Keep offline, reference and physical iPhone, iPad and Mac results separate by sender OS.

### Offline evidence (2026-12-28)

Base `c120b0d`, macOS arm64, stable Rust 1.100.1, default features, one Cargo job. Independent implementation against the task contracts, no upstream code or captures. Reference v1.73.7 and all physical sender checks not run. Full gates remain open.

- 12.2: `cargo test --locked --test access` initially failed with missing public API, then passed 3/3. `cargo clippy --locked --test access -- -D warnings` passed. Injected hostname, interface and randomness, checked 50-byte name limit (room for RAOP prefix), legacy and expanded triples, wrong port and collision rollback. Two synthetic instances retained ten leases after the third failed, then five, then zero. Not a native media socket test.

- 12.4: `cargo test --locked --test access` went from missing admission API to 6/6 passing, targeted clippy clean. Synthetic provider kept one enrollment across a policy restart, then two password proofs per mode. Bare modes drew and displayed three codes in total. Exact block and restriction rejected before verification. No grants or writes on expiry, rejected proof or revocation. The M8 review excludes fixed PIN and does not provide a pre-prompt sender ID or password proof. These paths require an injected provider, not a second trust store. Durable M10 and native device integration not exercised.

- 12.3: `cargo test --locked --test access` initially failed on missing Settings, Registrar and Beacon. Then 9/9 passed, plus `cargo test --locked --lib access::` 1/1 and `cargo clippy --locked --test access --lib -- -D warnings`. Two records used one actual dynamic control port and consistent effective features, then zero on loss. Each DNS-SD failure withdrew partial records, fallback required an owned beacon, collisions remained fatal. Unix files had the expected six native header bytes and exact invocation, with no partial files, overwrites or replacement removal. Requires a trusted parent directory. No LAN registrar, external advertiser or sender was exercised.

- 12.1: original `openplayd --receiver --check -nh` exited 1. `cargo test --offline --locked -j1 --bin openplayd --test access` now passed 11 binary and 13 integration tests. Synthetic home search exercised all winners, explicit replacement and missing explicit failure, quotes, overflow, ordered option and list equivalence, toggles, malformed and cross-mode flags. Help and version bypassed a broken file. Debug and rejection emitted no canaries. Occupied control failed, authenticated policies failed closed, a fresh loopback control slot answered OPTIONS and the simulated registrar released a temporary handoff. No external registration or radio. See final checks below.

- 12.2 and 12.3 follow-up: `e0e4d88` accepted a symlinked handoff parent in a private simulation. Descriptor-relative staging now rejects that alias, follows the original directory through rename, and leaves a replacement untouched. Two independent named receivers bound all roles on loopback, survived a third UDP conflict, and the second accepted a connection after the first stopped. Fake registrations fell from four to two to zero. `cargo clippy --offline --locked -j1 --all-targets -- -D warnings` and `cargo test --offline --locked -j1` passed (132 tests including 15 public access cases). Repository map and OpenSpec validation passed (23/23). No user credentials, OS trust stores, multicast, radio or real media devices used.

- Final standalone checks: `cargo build --offline --locked -j1 --bin openplayd` passed. `cargo fmt --check` initially found one leading blank line in the startup test module and passed after its removal. The combined API and persistent-provider dispatch was handed to the coordinator for integration, not compiled or exercised on this branch.
