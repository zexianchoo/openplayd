## Why

openplayd currently answers a local RTSP probe. UxPlay spans a C++ executable, a C session library, platform glue and renderers. Translating these files one by one would preserve coupling without demonstrating that a sender can actually play media. We will migrate observable behavior in independently testable slices.

## What Changes

- Pin a reference release and inventory every translation unit in [the design](design.md). Keep C outside the shipped daemon.
- Introduce typed control, session and media boundaries before adding a real renderer. Default to loopback. Enable only features that pass [the test plan](testing.md).
- Establish reproducible comparison fixtures, timing and resource budgets, and sender acceptance reports. Track work in [tasks](tasks.md).
- Do not claim full UxPlay parity. Recording, platform workarounds and protected playback are not initial goals.

## Capabilities

### New Capabilities
- `rust-receiver`: ownership, isolation, media delivery and recovery contracts for the planned receiver.
- `migration-testing`: parity evidence and release gates for each migration slice.

### Modified Capabilities
None in this planning change. The existing `rtsp-control` contract stays in force. A future body-aware protocol change must explicitly scope any exception to its no-body rule. [Discovery](../add-receiver-discovery/proposal.md) remains a separate change, not an implicit consequence of porting the network code.

## Impact

Future work affects Rust modules, CI, optional native media dependencies and physical-device testing. No runtime C dependency or LAN exposure is introduced by this plan.
