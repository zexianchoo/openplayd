## Why

M10 proposes sender volume and video profiles. Those alone cannot tell a caller which output ran, how its clock was set or whether sender reports agree with delivered frames. M12 proposes one output policy for Rust callers and the standalone CLI.

## What Changes

- Select or suppress outputs and distinguish reported latency from playback timing.
- Extend session volume with initial level, gain range and taper.
- Select and verify decoder, conversion, color and sink paths.
- Extend display profiles with window policy and separate sender and local frame reports.

## Impact

Related: [#5](https://github.com/zexianchoo/openplayd/issues/5), [#6](https://github.com/zexianchoo/openplayd/issues/6), [#21](https://github.com/zexianchoo/openplayd/issues/21). See the [parity inventory](../migrate-uxplay-to-rust/parity.md), [M10 prerequisites](../add-receiver-parity/tasks.md) and [T12 gate](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). No change to default loopback behavior. See the [offline checkpoints](tasks.md) for the implemented subset and outstanding physical checks.
