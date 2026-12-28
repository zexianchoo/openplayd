## ADDED Requirements

### Requirement: Private current-session files
The library and standalone CLI SHALL extend [M10 artwork](../../../add-receiver-parity/specs/now-playing-artwork/spec.md) with separate opt-ins for ALAC artwork (`-ca file`), metadata text (`-md file`) and session DACP information (`-dacp [file]`). Bare `-ca` selects display only. Map bare `-dacp` to the pinned home-file convention (`.uxplay.dacp`) subject to [private file safeguards](../../design.md#shared-t14-contract). Export does not authorize control requests.

#### Scenario: Valid updates
- **WHEN** current track or session data arrives for an enabled file
- **THEN** atomically publish only the corresponding validated image bytes, track text or two newline-terminated lines containing DACP-ID then Active-Remote, readable only by the owner.

#### Scenario: Stale or unsafe updates
- **WHEN** tracks change without artwork, values are oversized or malformed, publication fails or authorization ends
- **THEN** invalidate affected stale snapshots, reject embedded line breaks in control fields and remove all owned snapshots on session end without exposing their contents in diagnostics.

**T14 checks**

- Offline: apply the [protocol](../../design.md#verification-protocol) with two tracks, one image and synthetic control fields. Check each selection alone then together. Compare image bytes, expected title and artist text and exact two-line control bytes. Verify owner-only permissions, zero stale images on track two and zero files after disconnect. Repeat with an injected newline, one byte above each configured limit and a denied replacement. Require no partial or stale values.
- Reference: compare text labels, ordering, no-data placeholders, default paths and removal timing without retaining values.
- Devices: verify track changes, missing artwork and session replacement separately. Check control field presence and expiry locally without sending commands.
