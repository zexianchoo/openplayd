## ADDED Requirements

### Requirement: Direct media admission and output
The receiver SHALL support direct AirPlay video independently of screen mirroring, only for authorized sessions with a usable player. It SHALL support clear on-demand HLS and seekable ordinary video, including negotiated sender-assisted playlist delivery, without becoming an unrestricted URL proxy.

#### Scenario: Start and report playback
- **WHEN** an authorized sender selects the receiver in its video output picker and starts a supported clear source
- **THEN** the receiver plays synchronized video and audio and reports duration, position, rate and buffering based on actual output
- **AND** a failed source cannot leave an earlier picture reported as playing

#### Scenario: Reject unsafe requests
- **WHEN** an unowned request, unapproved target, unsafe redirect, unsupported protected source or oversized playlist arrives
- **THEN** the receiver rejects it before accessing the disallowed resource and reports a bounded error without disclosing secrets or losing the next valid session

### Requirement: Playback control and recovery
The receiver SHALL apply commands only to the owning session and acknowledge only applied playback changes. It SHALL bound stalls and distinguish buffering from a deliberate pause, end of stream or terminal error.

#### Scenario: Seek while playing or paused
- **WHEN** the sender seeks forward, backward or repeatedly, including during a rebuffer
- **THEN** only the latest valid target can commit, obsolete samples and callbacks are discarded, and audio and video resume together if playing
- **AND** a paused seek stays paused until resume and an invalid seek does not corrupt the last valid position

#### Scenario: Recover or fail explicitly
- **WHEN** a fetch stalls, a playlist fails or decoded output stops advancing unexpectedly
- **THEN** the player enters bounded recovery and resumes from the correct timeline or reports an actionable error by the configured deadline, never an indefinite playing state with frozen output

#### Scenario: Slow but steady source
- **WHEN** a source keeps sending at a useful pace, at least 4 KiB in 3 seconds, but too slowly for the next picture to be ready within the stall limit, while loading, after a seek or during playback
- **THEN** the player reports buffering and waits up to 60 seconds without a new picture, then reports a terminal error
- **AND** the first picture of an HLS segment does not wait for the segment after it
- **AND** a source that sends nothing or only trickles still ends within 15 seconds

#### Scenario: Replace or stop
- **WHEN** the sender changes clip, stops mid-fetch, disconnects or reconnects
- **THEN** stale jobs cannot publish, stop releases the prior player and its resources within two seconds, and a fresh direct or mirrored session can start without restarting the daemon
