## ADDED Requirements

### Requirement: Independent physical sender qualification
The tester SHALL run [parent T9](../../../migrate-uxplay-to-rust/testing.md) manually on a physical iPhone and a Mac separately for each claimed receiver OS and output backend. Only the native OS Screen Mirroring route with M8 authorization and observed physical display and sound SHALL count for the tested combination.

#### Scenario: Native selection and format change
- **WHEN** the operator opts in on a trusted LAN, explicitly selects the display and speaker, selects the receiver in the sender's OS Screen Mirroring picker and completes M8 authorization
- **THEN** an owned clear moving pattern and tone appear on those outputs, and rotating the iPhone or changing the Mac display resolution produces the correct new image geometry with continuing synchronized sound

#### Scenario: Manual physical timing
- **WHEN** the tester plays an owned numbered flash and tone once per second through the native mirror route and observes the physical display and speaker with a calibrated common timebase
- **THEN** apply the [parent measurement rules](../../../migrate-uxplay-to-rust/testing.md#measurement-and-device-runs): exclude 10 seconds of warm-up, score the next 1,800 pairs over 30 minutes, report nearest-rank p95 absolute A/V difference and count every missing pair
- **AND** require the parent clean-run limit of p95 at most 80 ms and zero misses, reporting physical measurements independently of sink scheduling, packet arrival or callback timing

#### Scenario: Stop, interruption and reconnect
- **WHEN** the tester stops from the sender, reconnects, interrupts the connection in a separate trial and reconnects again
- **THEN** output ceases, no session worker or owned socket remains within two seconds of each stop, and each new session requires a fresh authorization decision with no stale audio or image
- **AND** record interruption duration, drops, recovery time and final state separately from clean-run timing

#### Scenario: Missing or failed evidence
- **WHEN** a sender, grant, selected output or physical measurement is unavailable, or a run has a missing marker, excessive skew, stale output or late teardown
- **THEN** record the first unavailable step as blocked or the observed mismatch as failed and withhold the affected claim regardless of other sender or headless results

### Requirement: Route-specific evidence
The tester SHALL publish separate sanitized [evidence records](../../../migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case) for OS mirroring, YouTube viewed through OS mirroring, direct YouTube AirPlay and browser relay. Each record SHALL identify sender model and OS, receiver revision and OS, backend, route, fixture, steps, measurements and limitations.

#### Scenario: YouTube remains on the mirrored screen
- **WHEN** a permitted public clear clip plays while the OS continues mirroring the entire screen
- **THEN** record YouTube screen mirroring only, including the application version and observed route, without crediting direct playback

#### Scenario: Direct route, relay or protected media
- **WHEN** the player switches to direct AirPlay, only a browser relay or Cast path is available, or protected playback is required
- **THEN** stop scoring that interval as mirroring, keep protected flows blocked and evaluate any [direct YouTube route](../../../qualify-youtube-playback/specs/youtube-device/spec.md) independently of the [browser relay](../../../qualify-youtube-playback/specs/youtube-relay/spec.md)

[Task 10.2](../../tasks.md) · [#21](https://github.com/zexianchoo/openplayd/issues/21) · [M8 prerequisite #20](https://github.com/zexianchoo/openplayd/issues/20). These are manual procedures, not recorded results.
