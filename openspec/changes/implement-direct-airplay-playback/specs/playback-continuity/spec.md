## ADDED Requirements

### Requirement: Local end-to-end playback regression
The project SHALL run a deterministic offline test through the receiver, control path, media origin, decoder and both output sinks. It SHALL use generated seekable video and multi-segment HLS, not just mocked callbacks or a command acknowledgement.

#### Scenario: Repeated seeks and clock recovery
- **WHEN** each fixture plays for 60 seconds with forward, backward, near-end, paused and rapid successive seeks, including four seeks within 14 seconds, and a clip transition
- **THEN** each settled seek on healthy loopback presents the final target within one second of media time and resumes advancing output within three seconds of the last request or resume
- **AND** the test checks at least five seconds of subsequent motion and audio progress where content remains, A/V offset no greater than 150 ms after recovery, and no stale frames after commit

#### Scenario: Buffer starvation and faults
- **WHEN** the origin throttles, delays or drops a segment, returns a transient 404, fails a playlist during clip replacement, or stalls permanently, including a seek during buffering
- **THEN** record rebuffer count and duration, require resumption within five seconds of healthy input returning for recoverable cases, and require an explicit terminal result within 15 seconds for an unrecoverable stall
- **AND** stop during recovery and reconnect are tested without leaked workers or stale playback

#### Scenario: Freeze detector is trustworthy
- **WHEN** a moving fixture repeats a frame or stops presenting video for over two seconds despite available input and requested playback, even if audio or reported time advances
- **THEN** the harness fails the run with the last advancing frame and audio timestamps, detects independently stalled audio too, and distinguishes intentional pause, buffering, still content and end of stream
- **AND** a planted freeze fails while matched healthy and intentional pause controls pass

### Requirement: YouTube and ordinary video evidence
The project SHALL attempt local end-to-end playback checks for both YouTube and ordinary videos where feasible and report results by source and route. A browser-only seek, relay or mirrored screen SHALL NOT count as direct AirPlay acceptance.

#### Scenario: Opt-in YouTube run
- **WHEN** an authorized public clear YouTube video is available in the anonymous test player
- **THEN** exercise pause, seek in both directions, repeated scrub, rebuffer, recovery and next video during active playback, observing motion and audio downstream where available
- **AND** record which controls reached the receiver, actual route, measured gaps and any first blocked step without saving media, credentials or URLs with tokens

#### Scenario: Physical acceptance remains separate
- **WHEN** the local environment cannot initiate native AirPlay or a public source is unavailable
- **THEN** mark that route blocked, retain the offline fixture results and run the independent iPhone direct picker check for YouTube and ordinary video on the Dell before claiming device support
- **AND** record OS, player, receiver revision, timing, observed freezes, sound sync, stop and reconnect separately from screen mirroring
