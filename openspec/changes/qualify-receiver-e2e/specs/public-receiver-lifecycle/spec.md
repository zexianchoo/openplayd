## ADDED Requirements

### Requirement: Host a receiver without the CLI
The public Rust library SHALL support validated configuration, explicit start, effective capabilities, typed session outcomes and bounded shutdown without requiring a process-global signal handler, terminal or environment changes. The shipped CLI SHALL use that same lifecycle for shared behavior.

#### Scenario: Construction and explicit start
- **WHEN** a separate Cargo package constructs two receivers with independent configuration and starts one
- **THEN** construction has no network, storage or output side effects and only the started receiver binds its configured endpoints

#### Scenario: Failure isolation
- **WHEN** the second instance cannot bind or initialize a selected sink
- **THEN** the caller receives a typed error, partial resources are released and the first instance remains usable

#### Scenario: Shutdown during backpressure
- **WHEN** an owner stops a receiver with a blocked sink and then starts it again
- **THEN** within two seconds its workers and resources are released, the same ports can be reused and no prior output resumes

#### Verification
For [16.1](../../tasks.md), run [the consumer and CLI checks](../../runbook.md#entry-points) with public exports only. Compare sanitized session transitions, capabilities and resource counts, including noninteractive failure.

#### Loopback implementation checkpoint, 2026-12-28

`openplayd::receiver::Receiver` validates an endpoint without binding. `start` returns the bound address, effective routes and a bounded stream of terminal transport dispositions via `Running`. These are not pairing or playback verdicts. A slow observer can lose events. `shutdown` cancels sockets and waits up to two seconds for the supervisor. A timeout is a failure, not evidence of cleanup. The handle may be polled or stopped again. The CLI supplies its own signal, terminal, diagnostics and output policy.

On macOS arm64 with stable Rust 1.100.1, the [separate package](../../../../../tests/fixtures/m15/consumer/Cargo.toml) first failed with a missing `openplayd::receiver` import at `c120b0d`. After extraction its default-feature test passed: invalid wildcard refused, construction on an occupied endpoint, conflict isolation, two live OPTIONS probes, idle and partial-header disconnect, explicit and drop cleanup, immediate same-port reuse. Reproduce from the repository root:

```sh
cargo test --locked --manifest-path tests/fixtures/m15/consumer/Cargo.toml --target-dir target/m15
cargo build --locked --bin openplayd
cargo test --locked --test discovery_process --test control
python3 scripts/compare_m0.py
```

The fixture executable accepts `--port 0` and reports the same loopback readiness line as the CLI. One stdin byte or EOF requests fixture shutdown. The real CLI uses Ctrl+C. This is synthetic loopback evidence only. It does not qualify a native sender, multicast withdrawal, a physical renderer or an upstream comparison.

#### Clear publisher checkpoint, 2026-12-28

Both entry points use `receiver::Ingress` for `--receive l16 PORT [--sessions N]` and `--receive h264 PORT`. It does not advertise. The host opens its writer only after bind. `Running::wait` deliberately waits for the requested sessions, unlike `shutdown`. A sink that can block must observe `Cancellation` or bound its writes. An uncooperative writer can outlive a timeout, which never counts as successful cleanup.

The external suite first failed to import `Ingress` and `Cancellation` on `05e5a27`. After implementation all four tests passed with the consumer command above. Checks included invalid session counts, no sink open on bind conflict, bind rollback on sink failure, preserving a separate probe, waking a blocked writer with an observed L16 marker, restart with a distinct marker and a zero-budget timeout followed by a successful join. Functional checks on a busy host, not timing qualification. Build the separate executable for the [entry-point comparison](../../runbook.md#entry-points) with:

```sh
cargo build --locked --manifest-path tests/fixtures/m15/consumer/Cargo.toml --target-dir target/m15
```

#### Paired functional observations, 2026-12-28

Candidate `d408b1dea81524b0eaa764ec1a91de14edeaaa7c`, both default features, debug, same platform and compiler as above. The external sender from `237cebf9d76fcfd0ea2ad031a70d238bf5f3a176` drove the two binaries in turn with `python3 -B -m scripts.e2e.sender --cli <cli> --library <consumer>` from its archived scripts directory's parent. SHA-256:

| Binary | Digest |
| --- | --- |
| CLI | `c0c25a078ff42410d8afb23237c6d2c53106a0b9d335e6e349cc016dee220ba8` |
| Consumer | `fc6f582d524c4898bffaa67ab60142c13795b85c5806d1c16138607017946f7c` |

1. **13/14.** Consumer `video` failed at the process outcome check. Its exit code, output count and rebind were not retained by that driver. All CLI cases passed. The six other consumer cases matched the CLI.
2. **14/14.** Same binaries and checks, with additional exit and byte counters on failure. Both rebound on every case. Probe and refused route produced zero bytes, exits 0 and 1 respectively. PCM emitted 2,048 stereo samples, planted silence first differed at sample 1,024. Video, repeat and gap decoded 8, 8 and 7 pictures, with the planted differences first detected at picture 3 (zero-based). This retry does not clear the first failure or establish timing.

A [deterministic transport control](../../../integrate-receiver-runtime/specs/clear-ingress/spec.md#scenario-final-reply-to-a-departing-publisher) isolated a failure if a writer closes after accepting the first formatted fragment. The original formatter failed with `BrokenPipe` despite room for the whole reply. Staging the response before `write_all` passed that test and retained the error on a genuine partial write. This is not proof of the cause of the missing process result above. The default `cargo test --locked` run (115 passed including the doctest), the four external tests, formatting and default Clippy passed after the change.

#### Post-fix paired check, 2026-12-28

Candidate `bb4c8970572c670f35b2064a57324be2d3cc49f4`, same profiles and platform. Sender `5e5f73496a4d775ff5a94c3536230b08e95c80af`, same invocation, adds a synthetic H.264 sender that waits for the TEARDOWN reply and EOF before closing. It retains the independent FFmpeg publisher cases. SHA-256:

| Binary | Digest |
| --- | --- |
| CLI | `d6475c115cbf15deb6878627c4ad9c4aefa7da89b1ce767384f48c7a158b41ae` |
| Consumer | `9283f2817f255abbd3235d2458d1f5e5341e7dbb40a4d58638525fb657d3480d` |

**16/16 functional checks passed.** Both report sets passed the sender's `validate_reports` against these binaries. Every port rebound. Each entry produced zero bytes on probe and refusal, 2,048 samples on each PCM run and 8, 8, 8 and 7 decoded pictures on acknowledged video, FFmpeg video, repeat and gap. The silence and picture controls still detected their first planted differences at 1,024 and 3 respectively. This does not certify timing under load, native media, optional outputs or the full release matrix.
