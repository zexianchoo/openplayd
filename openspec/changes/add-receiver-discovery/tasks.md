Mapped to [M2 task 3.1](../migrate-uxplay-to-rust/tasks.md#3-m2-discovery). See [evidence and blockers](../implement-m2-discovery/evidence.md) for the distinction between library tests and daemon acceptance.

## 1. Configuration and transport

- [x] 1.1 Test default loopback mode and reject incomplete or unsafe LAN options. [Opt-in cases](../implement-m2-discovery/specs/discovery-acceptance/spec.md#requirement-offline-opt-in-and-interface-gate) and [daemon process tests](../implement-m2-discovery/evidence.md#combined-daemon-follow-up-base-f3f08dd) pass on macOS.
- [x] 1.2 Add explicit interface selection and bind before publishing. [Specific interface selected](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-specific-interface-selected) and [bound probe](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-bound-probe) cover the listener owner.

## 2. Discovery lifecycle

- [ ] 2.1 Evaluate backend licensing and interface scoping on all target platforms. [Source review](../implement-m2-discovery/design.md#backend-and-provenance-review) complete. [Platform verification](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-trusted-lan-acceptance) pending.
- [x] 2.2 Add a registrar adapter and verify records with a fake backend. [Scoped registration](../implement-m2-discovery/specs/discovery-acceptance/spec.md#requirement-scoped-registration-evidence) uses a fake registrar and offline DNS-SD records.
- [x] 2.3 Test [bind and registration failures](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-occupied-port-or-registration-denied) and [graceful withdrawal](../implement-m2-discovery/specs/discovery-acceptance/spec.md#requirement-lifetime-and-withdrawal-evidence) with a fake registrar.

## 3. Acceptance

- [ ] 3.1 Run formatting, Clippy and tests on Linux, macOS and Windows. Native compilation, Clippy and tests passed all three in [run 50873598194](https://github.com/zexianchoo/openplayd/actions/runs/50873598194). Formatting ran locally on macOS and on the Linux runner, not separately on Windows. [Missing runs](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-missing-or-inconclusive-run) cannot certify the matrix.
- [x] 3.2 [macOS to Debian observer](../implement-m2-discovery/evidence.md#two-host-retry-december-29-2026-utc). Resolve the service and complete an OPTIONS exchange from a second LAN host. Record OS, interface, result and shutdown behavior per [trusted LAN acceptance](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-trusted-lan-acceptance).
- [x] 3.3 [Document trusted-network usage](../implement-m2-discovery/design.md#migration-plan) and distinguish discovery from media support per [bound probe](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-bound-probe) and [trusted LAN acceptance](../implement-m2-discovery/specs/discovery-acceptance/spec.md#scenario-trusted-lan-acceptance).
