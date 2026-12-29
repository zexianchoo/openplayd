## Context

Play authorized, complete AES-128 HLS videos without exposing keys or remote playlists to FFmpeg.

## Decisions

Use `--hls-aes128` after the bind address or `Hls::with_aes128` under `direct`. Parse only whole MPEG-TS segments, AES-128 identity and NONE. RFC 8216 sections 4.3.2.4 and 5 define key scope and IVs. Retain the original sequence, not a rewritten seek index. Reject unsupported protection before key access. The relay uses RustCrypto aes 0.9.4 and cbc 0.2.1 (existing locked versions, MIT OR Apache-2.0, zeroize enabled) with PKCS#7. Only complete 188-byte transport packets go to the decoder. CBC has no integrity guarantee: packet checks are format checks, not authentication. No changes to local file output, recording or exports. No DRM, SAMPLE-AES, live video, encrypted maps or partial segments.

## Validation

[release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 17](../migrate-uxplay-to-rust/tasks.md) · [T16](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). See [tasks](tasks.md) for the offline checks. Keep physical sender, service compatibility and public TLS qualification separate.
