## ADDED Requirements

### Requirement: Opt-in local now-playing display

With operator opt-in the receiver SHALL display the authenticated owner's track metadata and inline JPEG or PNG cover. The library SHALL deliver bounded track updates to the configured sink only. It SHALL NOT log content, persist it by default or fetch remote media.

#### Scenario: Current track arrives

- **WHEN** the owner supplies title, artist, album and valid cover bytes for the current track with display enabled
- **THEN** the configured sink receives the current cover and matching plain text without interrupting audio

#### Scenario: Switch from music to video

- **WHEN** a standalone music session gives way to direct YouTube video or screen mirroring
- **THEN** the receiver clears the previous album art, metadata and reference without fetching thumbnails, and video is not covered by the music display

#### Scenario: Disclosure denied

- **WHEN** no artwork sink is enabled or a sender lacks authorization
- **THEN** no track data is published and audio delivery for the authorized owner continues

### Requirement: Bounded and current artwork

The receiver SHALL limit each text field to 4 KiB of UTF-8, each image to 4 MiB encoded and 4096 pixels per side, and decoded RGBA to 32 MiB. It SHALL keep at most one decode in flight and one pending replacement per session. It SHALL check session, track generation and update order before accepting input and again before publishing results.

#### Scenario: Invalid or late update

- **WHEN** input is malformed, oversized, unsupported, from another sender or a superseded decode completes late
- **THEN** the receiver discards the update without replacing current content or disrupting playback

#### Scenario: Track or ownership changes

- **WHEN** a new track starts, the owner clears state, playback stops, authorization expires, the session disconnects or display is disabled
- **THEN** the sink clears the previous text and image immediately and pending work cannot restore them, even if the next track lacks artwork

#### T10 verification

**Offline:** Use a loopback owner, memory sink and fake decoder. Send synthetic JPEG and PNG covers, delay one decode across a track change, test each bound exactly and one over, inject oversized images and URL references, then disconnect. Expect only current-owner updates to the selected sink, bounded rejection, no fetches and empty state after teardown.

**Physical:** On an isolated LAN, separately play owned local tracks with distinct embedded covers and one without from iPhone and Mac. Skip rapidly and stop. Check correct text and cover, no carryover and a blank display after stop. Record sender OS and distinguish missing sender updates from display failures.
