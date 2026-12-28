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
