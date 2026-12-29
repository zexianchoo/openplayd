# Migration test plan

T0–T20 below are proposed acceptance gates, **not** results. The reference binary, media fixtures, comparison runner and lab devices are not prerequisites for ordinary contributors.

## Run today

From the repository root with stable Rust and the OpenSpec CLI:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test control
openspec validate --all --strict --no-interactive
```

The Rust workflow builds and checks the native executable, lints and tests on Linux, macOS and Windows. Linux also checks formatting and the repository map. Run OpenSpec locally for contract changes. A passing loopback test proves neither C parity nor AirPlay interoperability.

## YouTube end-to-end checks

See the [opt-in player test](../qualify-youtube-playback/tasks.md) for browser playback through separate local PCM and H.264 sessions. This is an additional T5/T7 interoperability test, not an ordinary contributor requirement or certificate of sender support. An unavailable player blocks it. Do not substitute generated material for this case. Track direct playback and OS mirroring in separate device results.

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
| [T8 Native pairing](../implement-m8-pairing/tasks.md) | After T2, test first pairing, cancellation, disconnect and reconnect separately on iPhone and Mac. Replay timeout, expiry and stale decisions offline. | Only an unexpired, current-owner grant reaches Ready. No output on rejection, no inherited grant on reconnect, teardown within 2 s. Record real sender and receiver confirmation. |
| [T9 Native screen mirroring](../implement-m9-mirroring/tasks.md) | After T8, select OS Screen Mirroring on each sender. Test format change, physical A/V timing, interruption and reconnect. | Correct geometry and sound on selected devices, 1,800 physical pairs with zero misses and p95 ≤ 80 ms after warm-up, no stale output or live session resources after 2 s. |
| [T10 Receiver parity](../add-receiver-parity/tasks.md) | Run each task's offline cases, then compare with the pinned reference. Separately exercise iPhone and Mac restart and revocation, standalone music, rapid track changes, sender gain and each claimed video profile. Exercise library and CLI entry points. | Fresh grants only, exact pre-gain PCM on clean synthetic input, no stale covers, measured gain matches readback and actual video matches the selected profile. Require T8 for native sessions, T9 for mirrored output and the direct continuity checks for direct video. Report each task and route separately. |
| [T11 Receiver configuration and access](../configure-receiver-access/tasks.md) | Try configuration precedence, occupied ports, distinct receivers, simulated discovery loss and conflicting admission policies. | No accidental publication, partial binds or stale grants. Verify real discovery, denial, reconnect and revocation separately. |
| [T12 Media output](../configure-media-output/tasks.md) | Measure time-coded samples and color charts across sink, decoder, clock, gain and geometry choices. | Selected outputs and readbacks agree with observations. No unintended fallback. Qualify each actual device and backend. |
| [T13 Playback policies](../complete-playback-policies/tasks.md) | Switch tracks, owners and routes. Simulate feedback loss, stale completions and interrupted output. | Only current output survives. Verify recovery, window and inhibitor cleanup on the target platform. |
| [T14 Receiver media export](../export-receiver-media/tasks.md) | Use owned fixtures, reopen outputs, inspect a loopback collector and force disk and teardown failures. | No implicit export. Verify content, intended destinations, bounds, permissions, finalization and expiry. |
| [T15 Public library and end-to-end qualification](../qualify-receiver-e2e/tasks.md) | Run the [qualification runbook](../qualify-receiver-e2e/runbook.md) for each claimed route, including both entry points and reference, device and soak checks. | Require applicable earlier gates, observed output, bounded cleanup, restoration and reviewed evidence per combination. No substitution between tiers. |
| [T16 Opt-in encrypted HLS playback](../play-encrypted-hls/tasks.md) | Run the scoped parser, transport and generated paired tests. | Require actual picture and audio output across rotation and seeks, default refusal and invalid input controls. |
| [T17 Session-bound HLS access](../scope-hls-key-access/tasks.md) | Run the scoped parser, transport and generated paired tests. | Require bounded, origin-limited requests, refusal on expiry, cancellation and fresh session isolation. |
| [T18 Opt-in AirPlay PIN](../make-airplay-pin-opt-in/tasks.md) | Review guest support and exercise both policies with simulated and physical senders. | Require isolated guest reconnects, explicit PIN enforcement and no downgrade or guest registration. |
| [T19 Receiver metrics](../expose-receiver-metrics/tasks.md) | Scrape local CLI and paired sessions; compare matched runs before and after tuning. | Require bounded private aggregates, negative controls, teardown and preserved output. |
| [T20 Receiver lifecycle](../tune-receiver-lifecycle/tasks.md) | Alternate matched stop, scrape, contention and repeated PCM trials. | Require unmodified admission limits, exact markers, prompt cancellation, failure controls and rebind. |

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

## M0 lifecycle evidence

- `m0/lifecycle` / T0 / 2026-12-21 / issue #1. openplayd `84ef6f8bb49ceca9e73ad1ede9757aa17c5b798f`, macOS 27.3 arm64, stable Rust 1.100.1, debug, Python 3.14.6. Synthetic TCP client, no backend or plugins. [Later unmodified reference build](reference.md#reference-build-record).
- Manifest SHA-256 `58c76c93a665fd048b4b7db87992a79698a193d23ded670a410568395f5f3cab`, no random seed. Ran the commands above and the no-argument variant. Formatting, Clippy, 10 Rust tests, build, 13-component map and strict OpenSpec validation passed.
- **Match (specification-only)** in both modes. Invalid arguments and the competing bind exited 1 with fixed diagnostics. The first child and its same-port replacement returned 200, CSeq `01`, `Public: OPTIONS` and zero content length. Both exited on SIGTERM. No unexpected stdout or stderr. No mismatch. Separate in-memory changes to the expected status, CSeq or Public each failed at the first response.
- `lsof -nP -a -p <child-pid> -i` on the no-argument process showed one TCP listener at `127.0.0.1:7000` and no UDP sockets. No discovery code or registrar is wired into this build. This is a local socket snapshot and source check, not a LAN browse.
- UxPlay comparison, physical senders and other OS runs **not run** here. No compatibility claim or reviewed difference. Reviewer pending.

### T3 synthetic sessions

Run `cargo test --locked --test sessions` for lifecycle integration tests and `cargo test --locked --lib session` for the state/event unit table. Use synthetic decisions and a deterministic clock for denial, timeout and grant expiry. These tests do not exercise transport (#2), real providers, playback or devices.

## T4 headless audio

`src/media/` implements the [M4 source-map responsibilities](design.md#source-map-and-order) independently under GPL-3.0-only. No upstream code, external fixtures or new dependencies were imported. `Audio` accepts one stream of already separated RTP fields. It copies accepted payloads and hands owned frames to a synchronous sink. Playout times are metadata, not device scheduling.

- The first packet establishes the expected sequence and clock anchor. The packet limit also bounds forward distance to less than half the sequence space. Reject out-of-window input, empty payloads and byte overflows. An in-order packet bypasses the queue so it can unblock a full window.
- Poll the injected clock even during silence. At expiry, skip holes through the furthest due packet, then drain contiguous packets. Convert timestamps in delivery order, carrying fractional nanoseconds. Drop backward or half-range timestamp jumps without moving the last good anchor.
- **T4 scope:** this fixture predates session integration. `cargo test --locked --test av` now verifies grant-gated allocation, generations, flush, pause, expiry and teardown. `python3 scripts/check_ingress.py` exercises real RTSP input separately. Neither proves device playback.

### Simulated evidence, 2026-12-21, issue #5

`cargo test --locked --test audio` passed 8/8 on macOS 27.3 arm64, stable Rust 1.100.1, commit `dba7e2f775eae9942168b7ae074eca9b284661a7`. The [self-contained fixture and assertions](../../../tests/audio.rs) use deterministic generated PCM, a virtual clock and a null sink, with no plugins, sender or random seed. Fixture source SHA-256: `234d361faf99488b2b16128882a691f1e1f60a128493105a599897742fde18ad`.

| Case | Expected and observed |
| --- | --- |
| Wrap and duplicate | 65534, 0, 65535, 0, 1 produced 65534, 65535, 0, 1 at 0, 1, 2, 3 ms. Four packets, 64 bytes. |
| Missing 65535 | Only 65534 had been emitted by 9 ms. Poll at 10 ms released 0 and 1. One loss and one late drop. |
| Flush and limits | No stale delivery after reset. A full four-packet, 64-byte window could drain or flush. A separate 31-byte limit rejected a second 16-byte payload. |

Specification-only: the fixture injects typed packets directly, not a sender session. UxPlay comparison and physical playback were not run. No parity or device support is claimed.

### T7 preflight only

The [soak target](../../../tests/soak/main.rs) connects 100 times to one ephemeral loopback listener. Each connection uses the real `serve` function, checks two exact OPTIONS responses with distinct CSeq values, half-closes and requires EOF and a successful worker join within 2 s. It bypasses binary admission and has no session registry. Every tenth cycle reports test-process RSS in KiB via Unix `ps` or `unavailable`, not daemon memory. Run serially for measurements.

The [timing fixtures](../../../tests/soak/sync.rs) exercise the clean-run calculation on synthetic timestamps without sleeping. For sink integration, reserve a slot for each scheduled marker ID, leave missing observations empty and supply presentation times on one clock. Skip 10 warm-up slots, then score the next 1,800. Report nearest-rank p95 of complete pairs and count every incomplete or absent slot separately. This tests the calculation, not 30 minutes of playback.
