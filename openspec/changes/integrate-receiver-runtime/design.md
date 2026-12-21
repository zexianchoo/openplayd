## Context

The previous listeners could not accept a media packet. The M3 registry and M4 reorder queue were independently tested, not driven by a publisher.

## Decisions

Use an explicit loopback-only receive mode. Read a bounded SDP description for one clear track, then negotiate RTP over the same TCP connection. Bind the session to that connection. Check mode, payload type, packet framing, stream identity and state before decoding headers. Do not fetch SDP URLs. Keep the original 16 KiB control-header budget, a 4 KiB ANNOUNCE limit and per-frame deadlines. Forward normalized samples or Annex B bytes to a caller-owned pipe, keeping CI headless. Only a local operator can select this mode. It must not be combined with advertising.

## Risks / Trade-offs

A slow stdout consumer can block its single publisher. Receiving an untrusted stream into a decoder is outside this mode's trust model. The session has no password and is for trusted local senders only. No device certification follows from a software sender test.

## Migration Plan

Keep the three hosted runners. Check all combined features where native dependencies exist. Verify rollback to the default probe and do not publish a release on synthetic evidence.
