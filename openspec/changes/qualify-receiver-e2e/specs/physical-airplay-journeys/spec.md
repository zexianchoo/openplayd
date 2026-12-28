## ADDED Requirements

### Requirement: Prove native sender behavior at the physical outputs
Physical qualification SHALL require explicit operator opt-in, a dedicated test setup, real Apple senders and independently observed output per claimed route. Browser playback, a simulator, a mirrored screen and direct playback SHALL NOT substitute for each other.

#### Scenario: Separate sender routes
- **WHEN** an operator plays a native video and then mirrors the same content
- **THEN** the observed protocol, physical picture and sound, transport operations, reconnect and termination are recorded separately for each route

#### Scenario: Music and persistent trust
- **WHEN** a registered sender reconnects after restart, streams standalone audio and is then revoked
- **THEN** the new session proves authorization, changes of track and volume reach the selected outputs, and a later unauthorized attempt produces no output

#### Scenario: Missing precondition
- **WHEN** the owner has not opted in, another session is active or required output or restoration is unavailable
- **THEN** the run is blocked without changing live services or devices

#### Scenario: Interrupted trial
- **WHEN** a test ends, fails or is cancelled
- **THEN** the operator stops the candidate, restores prior configuration and verifies the previous route before releasing the test setup

#### Verification
For [16.4](../../tasks.md), run [physical journeys](../../runbook.md#physical-journeys) separately on each claimed sender and record measured outputs, observed route and restoration, including blocked cases.

2026-12-28: `python3 -B -m scripts.e2e.release claim.json` lists required manual checks without accessing hardware. Use the [claim format and preflight](../../../../../scripts/e2e/README.md) before a separately authorized trial. A different observed route, failed rollback or unverified previous service blocks promotion. The automated checks only validate synthetic records. No physical journey was run or passed.

### Requirement: Qualify movie playback from a web page
For each direct MP4 or on-demand HLS claim, qualification SHALL include a separate real Safari video-player handoff from an ordinary HTTPS page to the receiver. The browser playing locally, a naked media link, mirroring, and native-app playback SHALL NOT count as evidence of this handoff.

#### Scenario: Play a marked movie from the page
- **WHEN** a real sender selects the candidate in the page player's AirPlay picker and starts the authorized clear fixture
- **THEN** the receiver confirms the claimed direct route and the operator independently verifies at least 60 seconds of changing physical pictures and matching sound, pause, resume, seeks in both directions, replacement, stop, reconnect and restoration

#### Scenario: The website or media is incompatible
- **WHEN** the sender offers no AirPlay picker, selects mirroring instead, or passes an HTML page or protected stream instead of supported clear media
- **THEN** the direct case does not pass; the receiver must not browse a page, request website credentials or produce unauthorized output, and a subsequent supported movie plays without stale output

#### Verification
Follow [web movie handoff](../../runbook.md#web-movie-handoff) for each format. A separate `cli/web-device` report is mandatory; synthetic evidence tests only exercise record validation.
