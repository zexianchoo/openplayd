## ADDED Requirements

### Requirement: Local clear VOD output
The binary SHALL accept `--hls PATH` as an exclusive one-shot mode for a trusted local finite media playlist. It SHALL use the validated M6 playlist and M3 session lifecycle, write ordered clear MPEG-TS bytes only to stdout and stop without binding a listener or fetching URIs.

#### Scenario: FFmpeg VOD
- **WHEN** an owned FFmpeg version 3 VOD with flat sibling segments is supplied
- **THEN** each listed segment appears exactly once per entry in playlist order and decoded video frames and audio samples match the source

#### Scenario: Unsupported playlist
- **WHEN** the playlist is over 64 KiB, lacks ENDLIST, contains an unsupported tag including KEY, or names a path or URL instead of a flat filename
- **THEN** the process fails before output and does not resolve any segment

### Requirement: Bounded local segment admission
The reader SHALL reject symlink leaves, nonregular files, empty or oversized segments, invalid TS framing and scrambled packets. It SHALL hold at most one segment payload of up to 1 MiB plus a size probe. Failures SHALL exit nonzero without copying the failing segment to stdout.

#### Scenario: Invalid second segment
- **WHEN** the second entry is missing, not a regular file, exceeds the limit or has invalid packet headers
- **THEN** the process fails and at most the first segment has been emitted

#### Scenario: Symlink escape
- **WHEN** a sibling segment is a symlink to a file outside the playlist directory
- **THEN** no bytes from the target are emitted

**Verification**

[Issue #7](https://github.com/zexianchoo/openplayd/issues/7) · [Parent M6](../../../migrate-uxplay-to-rust/tasks.md#7-m6-hls) · [T6](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

Run `cargo test --locked --test hls_cli`, `cargo build --locked --bin openplayd` and `python3 scripts/check_hls.py` with FFmpeg and libx264. Expect all refusal cases to pass and identical decoded YUV and PCM bytes. See [evidence](../../evidence.md).
