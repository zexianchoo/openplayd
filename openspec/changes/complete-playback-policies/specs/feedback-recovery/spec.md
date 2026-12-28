## ADDED Requirements

### Requirement: Feedback deadlines reset only the affected owner
The receiver SHALL provide a configurable sender-feedback timeout in seconds for applicable native routes. The compatibility profile SHALL default to 15 seconds and treat zero as disabling only this timer. It SHALL NOT equate slow media input with a lost sender.

#### Scenario: Healthy feedback while buffering
- **WHEN** the origin is slow or playback is paused but authenticated feedback continues within the deadline
- **THEN** the session remains owned, and direct-source recovery is judged separately by the playback engine

#### Scenario: Silent peer
- **WHEN** feedback ceases for the configured positive interval while the connection is otherwise open
- **THEN** the receiver expires that owner once, releases session resources within two seconds of expiry and accepts a new authorized sender without a process restart

#### Scenario: Stale or disabled timeout
- **WHEN** feedback arrived just before the deadline, the owner changed or the timer is disabled
- **THEN** the old deadline cannot close the live session. EOF, explicit stop and grant expiry still trigger cleanup and another sender cannot refresh this deadline

#### Verification
For [14.3](../../tasks.md) advance a fake clock before, at and past the deadline with limits 0, 1 and 15. Inject stale timer delivery, another owner’s feedback and late output. Record expiry and cleanup independently. Compare -reset with a real sender on a controlled isolated network, reporting timer granularity and any reference differences.
