# Migration test plan

The local RTSP tests and T7 preflight run without a receiver or lab equipment. T0–T7 below are proposed acceptance gates, **not** results. The reference binary, media fixtures, comparison runner and lab devices are not prerequisites for ordinary contributors.

## Run today

From the repository root with stable Rust and the OpenSpec CLI:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test control
cargo test --locked --test soak -- --nocapture --test-threads=1
openspec validate --all --strict --no-interactive
```

The Rust workflow runs formatting, lint and tests on Linux, macOS and Windows. Run OpenSpec locally for contract changes. A passing loopback test proves neither C parity nor AirPlay interoperability.

### T7 preflight only

The [soak target](../../../tests/soak/main.rs) connects 100 times to one ephemeral loopback listener. Each connection uses the real `serve` function, checks two exact OPTIONS responses with distinct CSeq values, half-closes and requires EOF and a successful worker join within 2 s. It bypasses binary admission and has no session registry. Every tenth cycle reports test-process RSS in KiB via Unix `ps` or `unavailable`, not daemon memory. Run serially for measurements.

The [timing fixtures](../../../tests/soak/sync.rs) exercise the clean-run calculation on synthetic timestamps without sleeping. For sink integration, reserve a slot for each scheduled marker ID, leave missing observations empty and supply presentation times on one clock. Skip 10 warm-up slots, then score the next 1,800. Report nearest-rank p95 of complete pairs and count every incomplete or absent slot separately. This tests the calculation, not 30 minutes of playback.

## Differential replay protocol (planned)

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
