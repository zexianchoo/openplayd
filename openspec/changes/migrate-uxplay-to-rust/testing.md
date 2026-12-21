# Migration test plan

Local RTSP and isolated synthetic audio tests run today. The T0–T7 matrix below defines acceptance gates, **not** results. The reference binary, external media fixtures, comparison runner and lab devices are not prerequisites for ordinary contributors.

## Run today

From the repository root with stable Rust and the OpenSpec CLI:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test control
cargo test --locked --test audio
openspec validate --all --strict --no-interactive
```

The Rust workflow runs formatting, lint and tests on Linux, macOS and Windows. Run OpenSpec locally for contract changes. A passing loopback test proves neither C parity nor AirPlay interoperability.

## T4 headless audio

`src/media/` implements the [M4 source-map responsibilities](design.md#source-map-and-order) independently under GPL-3.0-only. No upstream code, external fixtures or new dependencies were imported. `Audio` accepts one stream of already separated RTP fields. It copies accepted payloads and hands owned frames to a synchronous sink. Playout times are metadata, not device scheduling.

- The first packet establishes the expected sequence and clock anchor. The packet limit also bounds forward distance to less than half the sequence space. Reject out-of-window input, empty payloads and byte overflows. An in-order packet bypasses the queue so it can unblock a full window.
- Poll the injected clock even during silence. At expiry, skip holes through the furthest due packet, then drain contiguous packets. Convert timestamps in delivery order, carrying fractional nanoseconds. Drop backward or half-range timestamp jumps without moving the last good anchor.
- **Integration blocked on #4:** the session owner must create one pipeline per authorized stream, tag input at ingress, drive polling, serialize flushes with session resets and drop the pipeline on close. No session, socket, codec or renderer integration is exercised here.

### Simulated evidence, 2026-12-21, issue #5

`cargo test --locked --test audio` passed 8/8 on macOS 27.3 arm64, stable Rust 1.100.1, commit `dba7e2f775eae9942168b7ae074eca9b284661a7`. The [self-contained fixture and assertions](../../../tests/audio.rs) use deterministic generated PCM, a virtual clock and a null sink, with no plugins, sender or random seed. Fixture source SHA-256: `234d361faf99488b2b16128882a691f1e1f60a128493105a599897742fde18ad`.

| Case | Expected and observed |
| --- | --- |
| Wrap and duplicate | 65534, 0, 65535, 0, 1 produced 65534, 65535, 0, 1 at 0, 1, 2, 3 ms. Four packets, 64 bytes. |
| Missing 65535 | Only 65534 had been emitted by 9 ms. Poll at 10 ms released 0 and 1. One loss and one late drop. |
| Flush and limits | No stale delivery after reset. A full four-packet, 64-byte window could drain or flush. A separate 31-byte limit rejected a second 16-byte payload. |

Specification-only: the fixture injects typed packets directly, not a sender session. UxPlay comparison and physical playback were not run. No parity or device support is claimed.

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
