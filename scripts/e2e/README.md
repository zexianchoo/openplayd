# Offline receiver qualification (#8, #20, #21)

Run from the repository root with Python 3.10+. Use only owned synthetic fixtures. Never put raw credentials, endpoints, personal identifiers or media in a record. Keep sanitized review artifacts separately by SHA-256. Digests identify inputs, not attestations of authenticity.

## Metrics and response time (20.4)

Build the default executable and run `python3 -B scripts/e2e/metrics.py` on POSIX. To compare two builds, supply paths to **trusted local** binaries in the order to run, for example `python3 -B scripts/e2e/metrics.py ./before ./after ./after ./before`. Use the same build profile and host. Each child gets fresh ephemeral loopback ports, 100 sequential OPTIONS connections and a parallel series of 100 scrapes, plus a partial request and a rejected path. Check that admitted connections match exactly, active connections drain, no private marker appears and SIGINT succeeds.

`status_line` measures connect through the RTSP status line; `options` and `metrics` include the complete reply through EOF. Child CPU includes startup and shutdown. These results describe the control plane, not a video speedup. Report all failures and machine load; keep timing out of pass/fail assertions.

For media, use `cargo test --locked --features direct --test direct telemetry_tracks_paired_playback_through_stop -- --nocapture`. A simulated paired sender plays generated MP4 through FFmpeg. Live HTTP shows active playback; final counts must equal the independent in-memory picture and stereo sinks and active gauges must drain. No physical device, public network or real credentials are needed.

## Loaded receiver checks (21.1–21.4)

Run `python3 -B -m scripts.e2e.contention --binary ./before --compare ./after --trials 4` on POSIX. See the [ranked baseline and case definitions](contention.md) and [T20 comparison](../../openspec/changes/tune-receiver-lifecycle/tasks.md). These tests keep clear PCM publication separate from control-plane scrapes.

## Short external sender check (16.2)

On POSIX with FFmpeg and libx264, build both **from the same clean candidate** with default features. The paired check needs the separate 16.1 `openplayd-consumer` fixture with `--receive` support. Missing binaries are errors, not skips. Never substitute an internal handler, test wrapper or a second copy of the CLI.

```sh
cargo build --locked --offline -j1 --bin openplayd
cargo build --locked --offline -j1 --manifest-path tests/fixtures/m15/consumer/Cargo.toml --target-dir target/m15
python3 -B -m unittest discover -s scripts/e2e -t .
python3 -B -m scripts.e2e.sender
```

`--cli PATH` and `--library PATH` select trusted local executables. Use `--entry cli` or `--entry library` for a **partial** check only. Save JSON lines with the Git revisions, feature flags, compiler and FFmpeg versions. The script hashes each executable, runs the synthetic continuity detector controls and launches each entry in turn. It prints counts, zero-based first mismatch and process observations, never raw diagnostics. A planted control passes only at its expected mismatch. Wall time and post-exchange exit/rebind duration are diagnostic only, not measured playout or teardown qualification.

* `probe`: invalid settings and bind collision, OPTIONS-only advertisement, rejected PLAY and subsequent OPTIONS, no output, normal CLI SIGINT or consumer stdin stop, immediate same-port restart. `disabled`: video refused by audio-only ingress, 415, exit 1, empty stdout. Each completed child must release its port.
* `pcm`: two independent publishers, sequence wrap, pause/flush/resume and teardown, 2,048 exact stereo sample frames from the output pipe. `silence`: replace the second marker stream with zeros, expect first mismatch at sample 1,024.
* `ack-video`: the Python publisher packetizes the FFmpeg-encoded pictures itself. It validates the RTSP responses through TEARDOWN, waits for EOF and independently decodes receiver stdout. Keep this check separate from the FFmpeg publisher controls below. Neither excuses a failure of the other.
* `video`: independent FFmpeg RTSP/TCP publisher with in-band parameter sets, eight lossless moving YUV pictures, second FFmpeg process decoding only receiver stdout. `repeat` and `gap` plant a duplicate and omission at picture 3. Every decoded byte must also match the respective planted source.

These are separate clear RTP sessions with memory capture, **not** native AirPlay, authentication, direct seeks, synchronized A/V, physical sinks or renderer evidence. A failed control invalidates the run. Native and timed cases remain separate in the [runbook](../../openspec/changes/qualify-receiver-e2e/runbook.md).

## Pinned differential (16.3)

```sh
python3 -B -m scripts.e2e.reference --list
python3 -B -m unittest scripts.e2e.test_reference
python3 -B -m scripts.e2e.reference --compare reference.json candidate.json
python3 -B -m scripts.e2e.reference --audit linux pairs.json
```

The list is a test plan, **not results**. It checks the frozen v1.73.7 pin, every switch and implicit group in [the local inventory](../../openspec/changes/migrate-uxplay-to-rust/parity.md), task links and [M0 defaults](../../openspec/changes/migrate-uxplay-to-rust/reference.md). One row per operand, with applicable platforms and required readings. No network, upstream invocation or baseline refresh. Review help, parser and manual independently before changing this catalogue or pin.

Use one JSON object per observation, reference first. Follow the [comparison protocol](../../openspec/changes/migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned). See `test_reference.capture` for the shape, not real evidence:

* `case` from `--list`, `revision` full Git SHA, `binary` executable SHA-256, `build` SHA-256 of the compiler, dependencies and flags manifest, `complete` boolean. Set false on missing dependencies or incomplete instrumentation.
* Identical `platform`, `arch`, `os_version`, `backend`, `plugins`, `sender` (versioned profile), `clock` (method), `fixture` and `settings` (last two SHA-256 of fixture and equivalent normalized settings). Use nonidentifying version labels.
* `observed`: exactly the named fields for the case. Integer measurements in identical units or SHA-256 of normalized structured observations. `events` covers ordered decisions, statuses, CSeq, required headers and semantic transitions. `cleanup` covers exit, withdrawal and residual resources. Compare relative timestamps, counts, decoded markers and selected formats, not encoded bytes. Normalize ephemeral IDs consistently. Exact comparison, no tolerance or wildcard. A match only means equal observations, not successful functionality.

First differing field in catalogue order wins. `--approval file.json` can classify **one exact** change as `different`, never a match. Include `field`, `expected`, `actual`, positive `issue`, `reviewer` role ID, `rationale` document SHA-256 and `regression` test ID. Non-match, blocked, missing or malformed records exit nonzero. Keep the original pair for investigation.

`--audit` checks one platform snapshot, an array of objects each containing `reference` and `candidate` observations and optional `approval`. It prints one result for each applicable case, including `not-run` for omissions, and rejects duplicate rows and mixed builds. Keep separate snapshots for different attempts. This is an offline file comparison only, never a timed run.

## Manual-only device gates and release evidence (16.4, 16.5)

For `direct-mp4` and `direct-hls`, the plan lists `web_checks` for a second `cli/web-device` artifact. Use the device record shape with those exact checks. Follow [web movie handoff](../../openspec/changes/qualify-receiver-e2e/runbook.md#web-movie-handoff). `native_picker` here means the system AirPlay picker invoked by the web player. `page_not_fetched` means the receiver did not retrieve the watch page in the successful direct session; the sender browses the page and hands off media, not HTML.

```sh
python3 -B -m unittest scripts.e2e.test_release
python3 -B -m scripts.e2e.release claim.json
python3 -B -m scripts.e2e.release claim.json --attempts attempts.json --artifacts reports
```

First review and freeze one claim per exact combination. The planning command prints its ID, mandatory cells and manual checklist, **never** a pass. No command operates a device, configures a host or starts a service. For a separately authorized physical trial follow [the manual runbook](../../openspec/changes/qualify-receiver-e2e/runbook.md#physical-journeys). Before changing anything require approval, isolation, idle service, calibrated equipment, safe volume, proven prior route and independent timed rollback. Missing prerequisites are `blocked`. On cancellation or failure restore and verify the previous service, discovery and playback too. No retries after failed restoration. Do not present browser, probe, synthetic or fallback routes as device evidence.

`test_release.CLAIM` and `positive` show the exact JSON shapes using **invented data**, never use them for promotion. A claim has full `revision`, CLI and external consumer digests `cli` and `library`, build manifest digest `build`, `features` list, `platform`, `arch`, `os_version`, `backend`, `plugins`, sender family `sender` (`iphone`, `ipad`, `mac`), `model` class, `sender_os`, `route` (`mirror`, `extended`, `alac`, `direct-mp4`, `direct-hls`, `youtube`) and `comparisons` list. Include all applicable switch and behavior IDs, not just the enforced route minimum. Review this list and prerequisite gates separately. No blanket platform or full parity result.

`attempts.json` is an array in collection order. Keep every attempt including failures, using a fresh artifact each time. Each row contains the `claim` ID, entry-specific `binary` digest, plan `cell`, `date` (YYYY-MM-DD), positive `issue`, `reviewer` role ID, per-cell `repeat` from 1, `result` (`pass`, `fail`, `blocked`, `invalid`, `different`, `not run`), `first_failure` (null only on success), `fixture` digest, `measured` object and `artifact` digest. Reports are regular files named by SHA-256 under `reports/`. First line: `release.identity(row_without_artifact)` followed by LF, then a nonempty sanitized report including reproduction, thresholds, actual observations, first mismatch and cleanup. `identity` is SHA-256 of compact, sorted-key, ASCII-escaped JSON. Limit 8 MiB per file and 4096 attempts. An absent row, non-pass, reused report, missing or mismatched file, bad measurement or invalid capture exits nonzero. Store attempts immutably outside the harness. Content checks cannot authenticate reviewers, detect omitted final attempts or prove a trial happened.

* `contract` counts applicable lower-tier tests. For each entry put the eight JSON objects from the short sender, in order, in `measured.cases` of its `clear-smoke` cell. The checker recomputes fixture digests, counts and planted mismatches and verifies binary identity, stop, rebind and refusal. This prerequisite does **not** fill `offline`, which requires independent observations of the actual claimed route, healthy and negative controls, zero residual resources and bounded stop.
* Also freeze `reference_binary` and `reference_build` digests and the versioned `reference_sender` profile in the claim. `reference/*` embeds the two matched records above for recomparison. The comparison sender can be synthetic and is independent of the physical sender. `device` records actual route, moving playback duration and every named manual check, including physical observation and restoration.
* `lifecycle` records 100 authorized play-and-stop cycles per entry. Include maximum observed queue levels, aggregate residual session resources at stop and recheck, errors and RSS every tenth cycle. Investigate growth before promotion. `sink-sync` and `physical-sync` are distinct. Supply 1,810 scheduled slots of `[flash_ms,tone_ms]` aligned to a shared zero. Skip ten warm-up slots. Each measured pair must fall in its own one-second slot centered on the scheduled instant. Nearest-rank p95 must be at most 80 ms.
* `jitter`, `loss-1pct`, `outage-2s` need observed injection, fixed matching seed across drivers, drops and recovery. Direct formats require named repeated cases from the runbook, not aggregate totals. For each record `quiet`, `awake`, `observed` (true only after verifying the stimulus), `stop_ms`, `live`, `expected` and `actual` (`freeze` for planted repeat, gap and seek, `silence` for planted missing audio, otherwise `pass` against the full case criteria). Keep the independent traces in the accompanying reports.
* `seek-while-starved` additionally needs `measured.recovery` for the existing controlled clip `a`: set zero at the first seek to 60 s. Record the origin's `held_ms` and `withheld_bytes` for that request, `last_seek_ms` for the superseding seek to 90 s and `restored_ms` when the stall ends. Include ordered `video` and `audio` output markers `[elapsed_ms, clip, media_ms]` through at least five seconds of resumed progress. The gate uses the continuity detector to recheck recovery from these traces. Never use player-reported position.
