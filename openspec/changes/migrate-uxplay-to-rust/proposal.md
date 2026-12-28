## Why

openplayd aims to reproduce all supported UxPlay functionality as a reusable Rust library with a standalone CLI. UxPlay spans a C++ executable, a C session library, platform glue and renderers. Translating these files one by one would preserve coupling without demonstrating that a sender can actually play media. We will migrate observable behavior in independently testable slices.

## What Changes

- Pin a reference release and inventory every translation unit in [the design](design.md). Keep C outside the shipped daemon.
- Introduce typed control, session and media boundaries before adding a real renderer. Default to loopback. Enable only features that pass [the test plan](testing.md).
- Establish reproducible comparison fixtures, timing and resource budgets, and sender acceptance reports. Track work in [tasks](tasks.md).
- Track every stable upstream feature in the [parity inventory](parity.md), including recording and platform-specific behavior. Do not claim parity until supported combinations have evidence.

## Capabilities

### New Capabilities
- `rust-receiver`: ownership, isolation, media delivery and recovery contracts for the planned receiver.
- `migration-testing`: parity evidence and release gates for each migration slice.

### Modified Capabilities
None in this planning change. The existing `rtsp-control` contract stays in force. A future body-aware protocol change must explicitly scope any exception to its no-body rule. [Discovery](../add-receiver-discovery/proposal.md) remains a separate change, not an implicit consequence of porting the network code.

## Impact

Future work affects Rust modules, CI, optional native media dependencies and physical-device testing. No runtime C dependency or LAN exposure is introduced by this plan.

## Tracking issues

These issues track implementation and verification. A proposed scenario does not imply the feature is available on `main`.

| Milestone | Integration prerequisites | Acceptance gate |
|---|---|---|
| [M0: Reference and configuration](https://github.com/zexianchoo/openplayd/issues/1) | None | [T0](testing.md#acceptance-matrix) |
| [M1: Transport](https://github.com/zexianchoo/openplayd/issues/2) | M0 | [T1](testing.md#acceptance-matrix) |
| [M2: Discovery](https://github.com/zexianchoo/openplayd/issues/3) | M1 | [T2](testing.md#acceptance-matrix) |
| [M3: Session lifecycle](https://github.com/zexianchoo/openplayd/issues/4) | M1 | [T3](testing.md#acceptance-matrix) |
| [M4: Audio](https://github.com/zexianchoo/openplayd/issues/5) | M3 | [T4](testing.md#acceptance-matrix) |
| [M5: Video and output](https://github.com/zexianchoo/openplayd/issues/6) | M4 | [T5](testing.md#acceptance-matrix) |
| [M6: HLS](https://github.com/zexianchoo/openplayd/issues/7) | M3, M5 | [T6](testing.md#acceptance-matrix) |
| [M7: Release readiness](https://github.com/zexianchoo/openplayd/issues/8) | M0 through M6 | [T7](testing.md#acceptance-matrix) |
| [M8: Native AirPlay pairing](https://github.com/zexianchoo/openplayd/issues/20) | M1, M2, M3 and reviewed provider | [T8](testing.md#acceptance-matrix) |
| [M9: Native screen mirroring](https://github.com/zexianchoo/openplayd/issues/21) | M4, M5, M8 and operator-selected outputs | [T9](testing.md#acceptance-matrix) |
| [M10: Receiver parity](../add-receiver-parity/proposal.md#impact) | M8 and M9 for relevant routes | [T10](testing.md#acceptance-matrix) |
| [M11: Receiver configuration and access](../configure-receiver-access/proposal.md#impact) | M2, M8 and 11.1 for registration | [T11](testing.md#acceptance-matrix) |
| [M12: Media output](../configure-media-output/proposal.md#impact) | M4, M5, M9 and applicable M10 routes | [T12](testing.md#acceptance-matrix) |
| [M13: Playback policies](../complete-playback-policies/proposal.md#impact) | M3, M6, direct playback and relevant output paths | [T13](testing.md#acceptance-matrix) |
| [M14: Receiver media export](../export-receiver-media/proposal.md#impact) | M4, M5 and appropriate native routes | [T14](testing.md#acceptance-matrix) |
| [M15: Public library and end-to-end qualification](../qualify-receiver-e2e/proposal.md#impact) | Start alongside M10. Qualify each route as it lands | [T15](testing.md#acceptance-matrix) |

M8 and M9 extend the original plan. Their numbers preserve existing issue references, not release order. M7 must collect T8 for native pairing claims and both T8 and T9 for native mirroring claims. Neither qualifies direct YouTube AirPlay.
