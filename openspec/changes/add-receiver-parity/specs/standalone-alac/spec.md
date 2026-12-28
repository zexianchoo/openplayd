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
