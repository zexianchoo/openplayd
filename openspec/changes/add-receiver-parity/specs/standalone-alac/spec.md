## ADDED Requirements

### Requirement: Standalone ALAC negotiation

For M10 task 11.2 the receiver SHALL advertise standalone ALAC only when explicitly enabled with an available operator-selected audio sink. It SHALL require the existing reviewed native authentication and session authorization path. The standalone route SHALL accept sender-pushed audio including 44.1 kHz, 16-bit stereo, without fetching media or requiring public network access.

#### Scenario: Audio without a screen

- **WHEN** the authorized owner negotiates a supported ALAC format and starts audio alone
- **THEN** the receiver schedules decoded PCM on the audio clock to the selected sink without starting a video player or waiting for video

#### Scenario: Negotiation refused

- **WHEN** the mode is disabled, authorization fails, the format is unsupported or the chosen sink is unavailable
- **THEN** setup fails without starting playback, selecting another device or falling back to unauthenticated ingress

### Requirement: Lossless decoding and bounded teardown

The receiver SHALL bound packet sizes, decoded frames, reorder and output queues, idle time and shutdown time. It SHALL isolate audio by owner and stream generation.

#### Scenario: Complete stream

- **WHEN** all valid packets arrive within the reorder window, including duplicates
- **THEN** decoded PCM before gain or conversion matches the original samples exactly in count, channel order and value

#### Scenario: Pause, resume and packet loss

- **WHEN** the owner pauses and resumes, then a packet misses its reorder deadline
- **THEN** the paused clock does not advance, playback resumes without a catch-up burst and the missing packet is counted once, never replayed late or counted as lossless delivery

#### Scenario: Interrupted stream

- **WHEN** a flush invalidates queued audio or a session ends through stop, disconnect, authorization expiry, timeout or sink failure
- **THEN** no stale samples reach output after reset and session end releases sockets, workers and sink within two seconds

#### T10 verification

**Offline:** Independently ALAC-encode synthetic stereo ramps with distinct channels. Replay over paired loopback with a fake clock and memory sink. Compare pre-gain PCM sample by sample. Repeat with refused setup, oversized frames, blocked output, pause, a missing packet across sequence wrap, flush and reconnect. Expect exact clean playback, bounded rejection or shutdown and no old audio.

**Physical:** On an isolated LAN, separately select audio output from iPhone and Mac with mirroring off. Play an owned local clip, pause, resume, stop and reconnect. Confirm negotiated ALAC, sound only at the selected sink and clean restart. Record sender OS and backend separately from synthetic fidelity evidence.

### Requirement: Fixed realtime profile

The realtime implementation SHALL accept only 352 stereo samples per access unit at 44,100 Hz, 16 bits per sample. It SHALL reject oversized packets and a decoder result of any other size. It SHALL NOT require a file, container, display or subprocess to decode a frame.

#### Scenario: Independently compressed ramp

- **WHEN** the receiver decodes the [owned FFmpeg fixture](../../../../../tests/fixtures/music/README.md)
- **THEN** the 704 signed samples in interleaved little-endian PCM equal the source ramp, including after a rejected truncated frame

Run `cargo test --locked --features discovery,mirroring --lib music::` and require exact byte equality. The feature combination provides existing native media adapters, not permission to start mirroring.

#### Scenario: Owner changes the timeline

- **WHEN** a verified sender issues PAUSE and RECORD around a gap, then FLUSH with `RTP-Info: seq=N;rtptime=T`
- **THEN** time spent paused advances neither the clock nor gap deadlines, pending frames are discarded on FLUSH, the sink resets before success, and the new generation starts at the declared sequence and timestamp
- **AND** ambiguous boundaries, late packets or a timestamp inconsistent with the new fixed packet size cannot restore old output

Run `cargo test --locked --features discovery,mirroring --lib --test native music::`. Expect exact samples in sequence order, one loss for the missing sequence across wrap, and both UDP ports reusable after stop or failure. The CLI checks refuse startup without explicit sound and a terminal. See [offline evidence](../../music.md) for limits.

#### Scenario: Bounded current-owner sink controls

- **WHEN** a supported stream is open and the paired sender provides RTSP parameters
- **THEN** only its own selected sink sees the body, MIME type, CSeq and optional RTP-Info, and an unsupported control is refused without stopping audio
- **AND** only that active music route admits DMAP up to 64 KiB, JPEG or PNG from 1 byte through 4 MiB, and empty `image/none`. Other parameters retain the 1 KiB limit. Invalid framing remains a terminal error.

Run `cargo test --locked --features discovery,mirroring --lib --test native music` to also check header limits without allocating oversized bodies, and the lossless output backpressure case using a silent child.

#### Scenario: Paired preflight and non-destructive pause

- **WHEN** a verified music connection sends `OPTIONS *` before the first SETUP or after TEARDOWN
- **THEN** it receives success without opening an output or closing the connection
- **AND** a PAUSE followed by RECORD without FLUSH retains the pending audio and resumes in sequence in the same generation

Run `cargo test --locked --features discovery,mirroring --test native music_preflight`. Expect two exact stereo frames after resume and no output while paused.
