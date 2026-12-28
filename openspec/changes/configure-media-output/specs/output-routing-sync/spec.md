## ADDED Requirements

### Requirement: Select outputs and clocks independently
The receiver SHALL support automatic or named audio sinks (`-as`), video alone (`-a` or `-as 0`), sound without a window (`-vs 0`) and explicit headless null outputs. It SHALL report `-al` in microseconds from 0 through 10 seconds, default 0.25 seconds, without adding that delay to playout.

#### Scenario: Independent settings
- **WHEN** latency is set to 0.5 seconds
- **THEN** the report is 500000 µs without moving playback deadlines

### Requirement: Route-specific audio clocks
Standalone ALAC synchronization to client video (`-async`, default off) and mirror audio synchronization to receiver video (`-vsync`, default on) SHALL independently accept enable, `no` or a signed audio offset strictly between -1000 and 1000 ms. Positive values delay sound.

#### Scenario: Sound without display
- **WHEN** a mirror session selects a named audio sink and suppresses video
- **THEN** the receiver requests a maximum of 1 fps, opens no window and delivers sound without waiting for a displayed picture

#### Scenario: Explicit headless modes
- **WHEN** both null outputs are selected
- **THEN** the receiver consumes media without selecting a device or a window, retaining the normal mirror clock and frame request
- **AND** selecting suppressed video instead requests at most one mirror fps and disables the picture wait

#### Scenario: Invalid timing or missing sink
- **WHEN** latency exceeds 10 seconds, an offset is ±1000 ms or a named sink is absent
- **THEN** setup fails before playback without opening a substitute device

**T12 procedure**

- Offline: feed ten paired markers to memory sinks. Expect ten deliveries per enabled branch, zero per suppressed branch and no physical opens. Check 250000 and 500000 µs reports for default and 0.5. At a virtual 2 s timestamp set ALAC +40 and mirror -20 ms. Expect 2040 and 1980 ms respectively. Disable each and verify no timestamp wait on that route.
- Reference: compare advertised latency, suppression, defaults and offset direction with pinned UxPlay.
- Device: select two real sinks in turn. Verify only the selected one sounds, then check silence and window absence separately. Measure flash/tone timing before and after each offset on both routes and compare with the reference.
