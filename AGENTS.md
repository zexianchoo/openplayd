# Working on openplayd

Read [CONTRIBUTING.md](CONTRIBUTING.md) and the relevant OpenSpec before editing. This is an independent GPL-3.0-only Rust rewrite of UxPlay. The current daemon is a loopback RTSP probe, not a working AirPlay receiver. Never present proposed features as available.

## Repository map

Keep one row per direct child of `src/`, `tests/`, `scripts/`, `.github/workflows/` and per active OpenSpec change or capability. Group nested files by their top-level directory. Describe responsibilities, not history.

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Binary, listener and connection admission |
| `src/lib.rs` | Per-connection deadlines, bounded TCP framing, response loop and library exports |
| `src/media/` | Clear RGBA fixture reassembly, video queue limits, generations and delivery |
| `src/output/` | Video sink contract, null counters and opt-in GStreamer adapter |
| `src/rtsp.rs` | Bodyless request validation, OPTIONS responses and parser unit tests |
| `tests/control.rs` | Loopback integration tests using ephemeral ports |
| `tests/gstreamer.rs` | Feature-gated native headless video and shutdown tests |
| `tests/t5.rs` | Deterministic synthetic flash, timing and interruption replay |
| `tests/video.rs` | Fragment, queue, format, recovery and sink lifecycle contracts |
| `scripts/check_agents.py` | Check that this map matches tracked paths |
| `.github/workflows/test.yml` | Stable Rust matrix and repository map check |
| `openspec/specs/rtsp-control/` | Current wire contract |
| `openspec/changes/add-receiver-discovery/` | Proposed opt-in LAN registration and withdrawal |
| `openspec/changes/implement-m5-video/` | Clear-video and renderer contracts, evidence and outstanding T5 gates |
| `openspec/changes/migrate-uxplay-to-rust/` | C/C++ source mapping, milestones, test gates and evidence format |

`Cargo.toml` and `Cargo.lock` define the crate and dependency set. See [MAINTAINING.md](MAINTAINING.md) for release and review guidance. Issue and PR templates live under `.github/`.

## Before implementation

- Read your issue, integration prerequisites, [source map](openspec/changes/migrate-uxplay-to-rust/design.md) and [test gate](openspec/changes/migrate-uxplay-to-rust/testing.md). Use one branch/worktree per issue. Never edit a sibling worktree or publish to main from a worker.
- If a prerequisite has not landed, work on separable fixtures and interfaces first. Do not duplicate the prerequisite. Record integration blockers in the handoff.
- Keep the default listener local. No implicit multicast or external network in tests. Use owned clear fixtures and deterministic clocks. Do not import protected playback components, credentials or private captures.
- The video library accepts ordered clear RGBA fixtures only, never listener traffic. Charge incomplete frames against both queue limits and require sync after loss or reset.
- Check existing tests first. Add a failing regression case before fixing a bug. Keep parsing independent of sockets and rendering. Bound inputs and queues. Return errors instead of panicking on sender data.
- Credit upstream adaptations with path, revision, notices and change date. Review new dependency licenses. Avoid unrelated lockfile changes.

## Before handoff

Run from the repository root with stable Rust. Stage new paths before checking the map.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/check_agents.py
openspec validate --all --strict --no-interactive
```

For optional renderer changes, with the GStreamer 1.20+ SDK and base plugins available, also run `cargo clippy --locked --features gstreamer --all-targets -- -D warnings` and `cargo test --locked --features gstreamer`. Keep tests headless with an explicit bounded appsink. See [M5 evidence](openspec/changes/implement-m5-video/evidence.md) for simulated versus native checks.

**Update this file in the same change** if you add, remove, rename or reassign a component, change commands, or alter an invariant. Fix affected links and retain other contributors' rows when resolving conflicts. Do not add task logs or placeholder modules. The map check detects path drift, not stale descriptions. Review those manually.

Report the issue, files changed, commands run, actual outcomes and remaining blockers. Separate simulated, reference and hardware results. Mark tasks complete only with evidence. Do not close an issue when its required device checks are missing.
