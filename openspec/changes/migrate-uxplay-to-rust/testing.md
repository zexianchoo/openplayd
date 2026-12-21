# Migration test plan

Local RTSP tests and the synthetic T0 process comparison are available. The matrix defines gates, not results. No reference binary, media fixtures or lab devices are needed for these local checks.

## Run today

From the repository root with stable Rust, Python 3 and the OpenSpec CLI:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test control
cargo build --locked
python3 scripts/compare_m0.py
python3 scripts/check_agents.py
openspec validate --all --strict --no-interactive
```

The Rust workflow includes ephemeral T0 on Linux, macOS and Windows. For the full gate also run `python3 scripts/compare_m0.py --default-port`. This requires the daemon to bind `127.0.0.1:7000` without arguments. A pre-existing listener that prevents startup blocks this case. Do not stop unrelated services. Run OpenSpec locally for contract changes.

The [runner](../../../scripts/compare_m0.py) launches only the local debug binary. It waits for that child's loopback bind before sending the [synthetic fixture](../../../tests/fixtures/m0/lifecycle/manifest.json). One segment at tick zero needs no clock advancement. Only the OS-assigned port is substituted, then reused for the conflicting instance and restart. Process termination tests OS socket release, not graceful session draining. Failures report the first affected step and reproduction command without printing child output or updating the fixture. Neither mode runs discovery or tests UxPlay parity.

## M0 lifecycle evidence

- `m0/lifecycle` / T0 / 2026-12-21 / issue #1. openplayd `84ef6f8bb49ceca9e73ad1ede9757aa17c5b798f`, macOS 27.3 arm64, stable Rust 1.100.1, debug, Python 3.14.6. Synthetic TCP client, no backend or plugins. [Reference build blocked](reference.md#reference-build-record).
- Manifest SHA-256 `58c76c93a665fd048b4b7db87992a79698a193d23ded670a410568395f5f3cab`, no random seed. Ran the commands above and the no-argument variant. Formatting, Clippy, 10 Rust tests, build, 13-component map and strict OpenSpec validation passed.
- **Match (specification-only)** in both modes. Invalid arguments and the competing bind exited 1 with fixed diagnostics. The first child and its same-port replacement returned 200, CSeq `01`, `Public: OPTIONS` and zero content length. Both exited on SIGTERM. No unexpected stdout or stderr. No mismatch. Separate in-memory changes to the expected status, CSeq or Public each failed at the first response.
- `lsof -nP -a -p <child-pid> -i` on the no-argument process showed one TCP listener at `127.0.0.1:7000` and no UDP sockets. No discovery code or registrar is wired into this build. This is a local socket snapshot and source check, not a LAN browse.
- UxPlay comparison, physical senders and other OS runs **not run** here. No compatibility claim or reviewed difference. Reviewer pending.

## Differential replay protocol

1. Build the [pinned reference](design.md) separately. Use an isolated test network, one receiver at a time, same sender, fixture, OS and backend. Record build flags and versions. Ordinary CI reads reviewed baselines, not the live upstream branch.
2. Give each case a stable ID under `tests/fixtures/<slice>/<case>/`. Include synthetic input, segmentation schedule, virtual clock ticks, expected semantic events, provenance and license. Keep credentials, device identifiers, PINs, signed URLs, private media and raw captures out of Git. Use owned or redistributable clear clips only.
3. Feed each receiver equivalent input. Compare status, CSeq, required headers, ordered session transitions, output counters and exit state. Normalize dates and ephemeral IDs using a consistent mapping, not a wildcard. Compare media timestamps relative to the first accepted sample. Do not compare compressed output bytes across decoders.
4. Classify each result `match`, `approved-difference`, `failed`, `blocked` or `not-run`. An approved difference needs rationale, reviewer, issue and regression test. Example: the probe advertises only OPTIONS, not all upstream methods. Never refresh expected output in the same step that tests it.
5. Publish the first mismatched event and a minimal sanitized reproduction. A blocked or missing device run cannot certify that device. Run negative framing cases against openplayd only, not third-party services.

## Acceptance matrix

| Gate | Stimulus | Pass condition |
|---|---|---|
| T0 Configuration | Default start, occupied port, shutdown, restart | Only loopback bound, no advertisement, bind failure exits nonzero, restart succeeds. No secret-bearing fields in logs. |
| T1 Wire | Split a probe at every byte boundary using a deterministic chunk reader. Pipeline two probes. Try EOF halfway through, 16,383/16,384 byte complete headers, 16,384 unterminated bytes, duplicate fields and out-of-range CSeq. | Same valid response regardless of chunking. Preserve order and CSeq. A truncated request produces no success. Invalid framing cannot turn a trailing request into a second command. |
| T2 Discovery | Fake registrar in CI, then browse from another LAN host. Occupied port, interface change and shutdown. | Exactly one registration on the selected interface after bind, reachable OPTIONS, withdrawal requested before teardown, none on failure. Distinguish cache delay from registration failure. |
| T3 Sessions | Table-test each state/event pair. Denied provider, provider timeout, two senders, duplicate stop, EOF during startup, delayed prior-generation completion. | Denial never allocates output. One cleanup per session. No state or buffer crosses sessions. Late events ignored. |
| T4 Audio | Fake clock with sequence 65534, 0, 65535, 0, 1 and one missing packet in a second run. Exercise timestamp wrap, late arrival and flush. | Within reorder window emit 65534, 65535, 0, 1 once. Advance past missing packet at deadline. Monotonic playout within generation and no pre-flush samples. |
| T5 Video/output | Feed timestamped clear color bars plus tone into null and real sinks. Change dimensions, pause, lose a frame, stall sink, disconnect. | Format precedes frames. Recover at next supported sync frame. No stale output after reset. Sink failure surfaces and cleanup still completes. Measure synchronization below. |
| T6 HLS | Local fixture server with two language tracks, seek during delayed response, playlist replacement, missing segment, stop during retry. | Selected language persists. Only latest seek commits. Bounded retries end with explicit failure. No requests after cancellation completes. |
| T7 Release | 100 connect/stop cycles, 30-minute clear A/V run and device matrix below. | Zero panics, deadlocks, leaked session slots or unexpected disconnects. Every advertised combination has evidence. |

## Measurement and device runs

Proposed initial thresholds, to be calibrated with published baseline data before enabling playback:

- Generate a synchronized flash and tone every second. After 10 s warm-up, compute absolute presentation-time difference per pair at the sink, not packet arrival. Require p95 ≤ 80 ms over 30 minutes and report missed pairs separately. A missing marker fails the clean run. Measure actual device output separately from sink scheduling.
- Record queue bytes and packet counts at every enqueue. Neither may exceed its configured limit. Require zero live session workers and zero owned session sockets within 2 s of each stop. Sample resident memory every 10 cycles and investigate upward drift before release.
- Repeat with fixed seeds for jitter, 1% loss and 2 s interruption. Record recovery time, drop counts and final state separately from clean-run latency. No crash, infinite retry or unbounded queue is acceptable.
- For each claimed receiver OS and output backend, record iPhone/iOS and Mac/macOS sender versions separately. Check discovery, authorization, audio, mirroring, pause/resume, stop, reconnect and supported HLS independently. Run on a trusted LAN. Unsupported protected paths stay blocked. No blanket platform claims from one sender.

## Evidence record (one per case)

```text
case / gate / date / issue:
openplayd SHA / UxPlay SHA or specification-only reason:
receiver OS+arch / backend+plugins / sender OS+model:
fixture ID+checksum / seed / command or manual steps:
expected / actual / first mismatch / measurements:
result / known limitation / sanitized artifact link / reviewer:
```
