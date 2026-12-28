## ADDED Requirements

### Requirement: Explicit RTP sinks
The library and standalone CLI SHALL forward only selected authorized clear streams to independently configured trusted sinks under [shared limits](../../design.md#shared-t14-contract). Map `-artp` to decoded L16 audio and `-vrtp` to H.264 or H.265 RTP payloads. Document supported payloader options and sink mappings. Warn that RTP exposes clear media.

#### Scenario: Selected routes
- **WHEN** one or both routes are enabled
- **THEN** packetize only the selected streams with configured payload types, per-stream sequence numbers and media-clock timestamps, without forwarding incoming transport headers.

#### Scenario: Invalid or failed sink
- **WHEN** a destination is missing, sender-supplied or invalid, or a sink fails
- **THEN** reject or stop that route without fallback, redirection or blocking another route. Send no packets after teardown.

**T14 checks**

- Offline: use the [protocol](../../design.md#verification-protocol) with separate loopback receivers and an unselected observer. Send one second of 44.1 kHz stereo and 30 frames per video codec, including fragmented pictures. Independently depayload and require 44,100 matching L16 sample pairs, 30 decodable pictures, consecutive sequence numbers modulo 65536, correct audio sample offsets and 3000 video ticks per frame at 90 kHz. Require zero observer packets. Fail audio halfway and require all video frames. Drain then observe one second of silence after stop.
- Reference: compare negotiated payload types, clocks, parameter sets and local output behavior with equivalent payloader and sink settings.
- Devices: verify each route alone and together with an independent receiver, including a reconnect with no previous-session packets.
