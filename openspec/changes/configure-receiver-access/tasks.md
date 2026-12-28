## 12. M11 receiver configuration and access

[Parent tasks](../migrate-uxplay-to-rust/tasks.md) · [T11](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Related issues](proposal.md#impact)

- [ ] 12.1 [Receiver startup](specs/receiver-startup/spec.md): resolve files and arguments, check information exits and safe diagnostics.
- [ ] 12.2 [Receiver identity and ports](specs/receiver-identity-ports/spec.md): exercise name and ID selection, port expansion and concurrent receivers.
- [ ] 12.3 [Receiver discovery paths](specs/receiver-discovery-paths/spec.md): qualify both DNS-SD services, BLE handoff, loss and withdrawal using 12.2 endpoints.
- [ ] 12.4 [Receiver admission](specs/receiver-admission/spec.md): enforce device lists and credential modes, then verify return and revocation with M10 11.1.

## T11 evidence required

Start with failing offline cases. Compare an independent Rust caller and the standalone CLI for shared behavior. Check process-only options separately. Follow the [comparison protocol](../migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned) against unmodified v1.73.7. Record revisions, platform, features, providers, sanitized steps, expected and observed counts, differences and blockers per task. Keep offline, reference and physical iPhone, iPad and Mac results separate by sender OS. No results claimed.
