## ADDED Requirements

### Requirement: Isolate guest playback from trusted pairing
The receiver SHALL keep a provider-approved encrypted guest session short-lived, scoped to one owner and separate from verified controller trust.

#### Scenario: Expected behavior
- **WHEN** a guest plays, stops and reconnects
- **THEN** each session is freshly authorized, expires independently and leaves no enrollment or surviving media access

#### Scenario: Refusal or regression
- **WHEN** a PIN is wrong, late or replayed, or a previous guest tries to control a replacement
- **THEN** refuse the attempt without fallback, output or registry mutation

Verification: Run independent simulated senders, then an iPhone and a Mac for each claimed route. Verify PIN-free start, actual picture or sound, stop and reconnect. Repeat with explicit PIN and wrong-code refusal. Inspect redacted results and unchanged trust state. Do not record PINs.
