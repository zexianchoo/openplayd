## Why

Tests alone do not explicitly verify the named daemon output. The current Rust workflow also allocates a fourth runner for the map and duplicates branch push and PR work.

## What Changes

- Check the native debug executable on the three UxPlay v1.73.7 platform families in the existing Rust matrix.
- Limit events, time and permissions. Run repository-wide checks once on Linux.

## Impact

CI only. This supports [#8](https://github.com/zexianchoo/openplayd/issues/8) and [migration task 8.1](../migrate-uxplay-to-rust/tasks.md) without satisfying [T7](../migrate-uxplay-to-rust/testing.md). No release, device or interoperability claim.
