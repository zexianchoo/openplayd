## Context

Allow an origin to authorize key access with a signed URL. A playlist is not authority to fetch arbitrary network secrets.

## Decisions

Extend M16 with per-fetch authorization. Preserve a signed query only on its named request. No ambient cookies, account credentials, login flows or inherited authorization headers. Require HTTPS and same-origin key and media playlist; the only HTTP exception is an explicitly allowed numeric loopback test address. Deny key redirects and partial key bodies. Keep the address guard and bounded read deadlines. Obtain a fresh 16-byte key for each encrypted segment fetch, including lookahead, and wipe the receiver-owned key on drop. Never reuse decrypted cache entries after seek. A server refusal prevents new decryption, not playback of bytes already delivered. Stop, replacement and disconnect cancel the owner’s requests. Tests use generated clips and synthetic keys only.

Use the locked Rust log facade to check the effective maximum level. With AES-128 enabled, refuse loading at Debug or Trace before contact, and check again before sensitive requests. The host must keep the level at Info or lower throughout playback. The receiver does not change the host logger.

## Validation

[release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 18](../migrate-uxplay-to-rust/tasks.md) · [T17](../migrate-uxplay-to-rust/testing.md#acceptance-matrix). See [tasks](tasks.md) for the offline checks. Keep physical sender, service compatibility and public TLS qualification separate.
