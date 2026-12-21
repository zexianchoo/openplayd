[Issue #5](https://github.com/zexianchoo/openplayd/issues/5) · [Parent M4 checklist](../migrate-uxplay-to-rust/tasks.md#5-m4-audio) · [T4 gate and fixture provenance](../migrate-uxplay-to-rust/testing.md#t4-headless-audio)

## 5. M4 Audio

- [x] 5.1 [Audio clock and reordering](specs/audio-clock-reordering/spec.md): verify the virtual clock, timestamp conversion, bounded reorder window and flush.
- [x] 5.2 [Audio null output](specs/audio-null-output/spec.md): verify synthetic audio delivery under T4 wrap and loss.

## Evidence and blockers

The [synthetic harness](../../../tests/audio.rs) and library landed locally in `dba7e2f`. Only specification-based tests apply. Reference comparison and physical sender or speaker checks were not run.

### 5.1 Clock and reordering

2026-12-21, macOS 27.3 arm64, stable Rust 1.100.1: `cargo test --locked --test audio` passed 8/8. `cargo test --locked --test audio arrival_at_deadline` passed 1/1. At 10 ms the tied arrival was late and the younger gap stayed pending until 19 ms. The 64-byte window drained or flushed at four packets. A 31-byte budget rejected the second 16-byte packet.

The tests drive time and tag input directly. Session-driven polling, generation capture and reset serialization remain blocked on [M3 #4](https://github.com/zexianchoo/openplayd/issues/4).

### 5.2 Null output

2026-12-21, same host and toolchain: the [three focused commands](specs/audio-null-output/spec.md) each passed 1/1. Wrap produced 65534, 65535, 0, 1 (64 bytes). Loss produced 65534, 0, 1 without a late write. Only fresh packet 1 reached the sink after flush. The fixture SHA-256 matched the parent T4 record.

The synthetic harness owns the null sink. Creating and dropping it with an authorized session awaits #4. No hardware output is enabled or verified.

### Change validation

Strict validation initially rejected the replay notes outside the archived sections and then as oversized requirement text. With the notes alongside the replay scenarios, `openspec validate --all --strict --no-interactive` passed 4/4 and `python3 scripts/check_agents.py` covered 12 components after staging.
