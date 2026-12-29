## ADDED Requirements

### Requirement: Explicit native mirror admission
The receiver SHALL negotiate only an explicitly enabled native Screen Mirroring route for supported clear media with a current M8 grant bound to the requesting session. It SHALL require operator-selected display and audio outputs and SHALL NOT substitute a default device, relay or protected playback path.

#### Scenario: Supported selection
- **WHEN** an authorized sender requests the supported route with valid media parameters and both selected outputs are available
- **THEN** one paired owner starts both outputs for that session and reports success only after both acknowledge startup

#### Scenario: Disabled or unavailable route
- **WHEN** opt-in, the M8 provider, a supported media path or either selected endpoint is missing
- **THEN** the receiver omits the mirror capability and refuses an attempted start without opening a renderer

#### Scenario: Invalid authorization or unsupported input
- **WHEN** a request lacks a grant, uses another session's grant, exceeds negotiation limits or requests unsupported or protected media
- **THEN** the request fails without media allocation, output or fallback and leaves unrelated sessions unaffected

### Requirement: Experimental mode
Until the two-output and synchronization requirements in this spec are met, the receiver SHALL offer mirroring only through the explicit `--mirror` option, and its help SHALL call the mode experimental. This mode SHALL NOT count as their evidence.

#### Scenario: Advertised features
- **WHEN** `--mirror` runs
- **THEN** it advertises feature bits 7, 14, 30, 40, 46 and 48, and every other mode omits bits 7, 14, 30 and 40
- **AND** bit 40 (buffered audio) is recorded as an overclaim, needed because without it the tested Mac uses an older session that never paired
- **AND** `--sound` adds bits 9 and 21, because the tested Mac asks for sound only with both, and no other mode advertises them

#### Scenario: Described display
- **WHEN** a sender requests `/info`
- **THEN** `--mirror` describes one 1920x1080 display at up to 30 frames per second, because the tested Mac otherwise pairs and stops before asking for video, and every other mode describes none

#### Scenario: Player unavailable or already in use
- **WHEN** `ffplay` cannot run at startup
- **THEN** startup fails before listening or advertising
- **AND** a second video stream is refused while one window is open, and a second sound stream while one is playing

#### Scenario: Player stalls or closes
- **WHEN** more than 32 MiB of video waits for the player, or its window is closed
- **THEN** the session ends without a blocked write and the player process is stopped

### Requirement: Experimental mirrored sound
The receiver SHALL play mirrored sound only when the operator adds `--sound` to `--mirror`. It SHALL accept one type 96 stream per session, alone or beside video, in the same `SETUP` or a later one. It SHALL NOT log the stream key, audio or sender values. Sound SHALL follow the video by the sender's clock where that is known. Delay in the players and devices is not corrected, so this does not meet the synchronization requirement in this spec.

#### Scenario: Selected sound output
- **WHEN** the operator starts `--mirror` with `--sound DEVICE`
- **THEN** sound plays only on the output with exactly that name, and `--sound` alone uses the system's default output
- **AND** if the output does not open, or the player ignores the choice, startup fails before listening or advertising and no other output is used

#### Scenario: First PCM frame at the player
- **WHEN** `python3 scripts/check_player_delay.py --only sound --runs 1 --seconds 8` sends numbered stereo frames to `ffplay` using the receiver's sound arguments
- **THEN** after any initial silence the SDL disk driver receives frame zero first, not a stream with its opening audio discarded during probing
- **AND** missing or nonzero first frames fail this silent check without claiming physical playback

#### Scenario: Supported sound request
- **WHEN** a paired session requests type 96 with `ct` 8, `spf` 480, `audioFormat` 0x1000000 and either a 32-byte `shk` or, without one, a `streamConnectionID`
- **THEN** the reply names a data and a control UDP port, and in-order AAC-ELD frames reach the sound output as 44.1 kHz stereo PCM
- **AND** without `shk`, the key is derived from that connection's pairing secret and stream ID, as for video

#### Scenario: Sound that is ahead of the picture
- **WHEN** a sync packet and a video frame show that a sound frame is due up to 500 ms later than now
- **THEN** it plays when a picture from the same sender time would be shown, and at most 64 frames wait

#### Scenario: Sound that falls behind the picture
- **WHEN** sound has waited for the picture, and frames are then 50 ms to 5 s overdue after a network stall or because pictures arrive sooner
- **THEN** they are dropped, so that later sound stays with the picture
- **AND** if overdue frames recur for more than a second with at most 200 ms between them and no early frame, it plays as soon as it is in order until a frame is early again
- **AND** while dropping overdue sound, a gap longer than 200 ms between overdue frames restarts the one-second timer

#### Scenario: Sender clock restarts
- **WHEN** a video frame's time is more than 500 ms before that of the previous frame
- **THEN** the earlier picture delay is forgotten, and sound follows the new clock from its next sync packet

#### Scenario: No believable timing
- **WHEN** there is no sync packet or no video, or the two clocks differ by more than 500 ms, also after allowing for years counted from 1900 or 1970
- **THEN** sound plays as soon as it is in order

#### Scenario: Refused sound request
- **WHEN** `--sound` is absent, a format value differs, a field is missing or malformed, the newer `streamConnections` layout is used, or a stream of that type is already running or listed twice
- **THEN** the whole `SETUP` fails before any output opens for it, including video in the same request

#### Scenario: Lost, late, damaged or foreign packets
- **WHEN** a packet is missing for 100 ms, fails authentication, does not decode or comes from another host
- **THEN** it is skipped, no more than 32 frames wait behind a gap, and later sound still plays
- **AND** a decoder panic is contained and counts as a damaged frame

#### Scenario: Sound output stalls or closes
- **WHEN** more than 64 KiB of sound waits for the player
- **THEN** later sound is dropped until there is room, without a blocked write
- **AND** if the player exits, the session ends

#### Scenario: Sound teardown
- **WHEN** the sender stops the sound stream or the session, disconnects, or its grant expires
- **THEN** the sound worker is joined and its output closed, and stopping one stream leaves the other running

### Requirement: Confined FairPlay setup and mirror keys
The receiver SHALL use FairPlay only to answer `/fp-setup` and unwrap the session key of an authorized screen-mirroring session. It SHALL NOT expose that route or its feature bit outside opt-in mirroring mode, or write handshake or key material to diagnostics.

#### Scenario: Authorized mirroring session
- **WHEN** a sender holding a current M8 grant completes `/fp-setup` and starts a screen stream without a wrapped key
- **THEN** the stream key is derived from that connection's pairing secret and stream ID, and is discarded when the session ends

#### Scenario: Frame fails authentication
- **WHEN** a video frame does not authenticate with its header and expected frame count
- **THEN** the stream stops and none of that frame reaches a decoder

#### Scenario: Wrapped key
- **WHEN** the session `SETUP` carries a wrapped key
- **THEN** it is unwrapped for that connection only if the unwrap is built in, and otherwise the request fails without allocating media

#### Scenario: Missing grant, wrong order or malformed message
- **WHEN** `/fp-setup` arrives without a grant, a wrapped key arrives before the handshake, or a message has the wrong length, version or mode
- **THEN** the request fails without allocating media and no key material appears in logs or replies

#### Scenario: Mirroring not enabled
- **WHEN** the receiver runs the default probe or pairing-only native mode
- **THEN** it does not advertise FairPlay authentication and refuses `/fp-setup`

### Requirement: Bounded synchronized delivery and shutdown
Each mirror session SHALL use one monotonic A/V clock, generation-tagged samples and byte and count limits for incomplete and queued media. It SHALL keep cancellation independent of capacity and release both outputs on terminal failure.

#### Scenario: Orientation change and loss recovery
- **WHEN** the sender changes orientation or dimensions, then loses a video frame
- **THEN** the new format precedes its pixels, stale samples cannot cross the reset and dependent video waits for the next supported sync frame without resetting the audio clock independently

#### Scenario: Interruption under pressure
- **WHEN** an output stalls at capacity and the grant expires, the connection ends, a deadline expires or stop is requested twice
- **THEN** neither budget is exceeded, cancellation discards pending media, both outputs stop and the owner releases workers, sockets and its registry slot once

#### Scenario: Partial startup or runtime failure
- **WHEN** the second output fails to start or a running sink reports an error
- **THEN** the session surfaces failure, tears down both paths and cannot resume with the prior grant or generation

#### Scenario: Offline contract replay
- **WHEN** a contributor runs the proposed `cargo test --locked --test mirror_session` with synthetic decisions, owned clear fragments, a deterministic clock and fault-injecting sinks
- **THEN** ordered output, zero unauthorized allocations, queue peaks, stale drops and single teardown are asserted without LAN or device access

The target is planned, not available evidence. [Task 10.1](../../tasks.md) · [#21](https://github.com/zexianchoo/openplayd/issues/21) · [T9](../../../migrate-uxplay-to-rust/testing.md).
