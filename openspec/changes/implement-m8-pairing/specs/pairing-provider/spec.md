## ADDED Requirements

### Requirement: Explicit native admission
The receiver SHALL keep native admission disabled unless explicitly configured on a selected interface with a reviewed provider and an approved bounded wire contract. The default probe SHALL retain its bodyless behavior.

#### Scenario: A configured session receives a timely grant
- **WHEN** an admitted sender submits a valid request and its own provider returns an unexpired grant before the deadline
- **THEN** only that owner reaches Ready, with no media output allocated until a separate authorized start

#### Scenario: Provider or wire contract unavailable
- **WHEN** native mode is requested without a supported provider or approved request contract
- **THEN** fail native startup before advertising, without falling back to the local publisher or synthetic policy

#### Scenario: Selected interface cannot announce
- **WHEN** discovery is requested and a multicast send on the selected interface fails, for example because macOS denies Local Network access
- **THEN** startup fails, closes the listener and does not claim to be advertising
- **AND** a denied macOS permission is named in the message

#### Scenario: Advertised identity
- **WHEN** pairing-only native mode advertises
- **THEN** TXT carries `pi` and `psi`, because macOS discards a receiver without `psi`, and claims no media feature

#### Scenario: PIN length
- **WHEN** a PIN is needed
- **THEN** pairing-only mode draws six digits and opt-in mirroring mode draws four, because the one Mac tested failed with six
- **AND** each PIN is random, a wrong guess replaces it, a completed pairing spends it, and the guess limits are the same for both lengths

#### Scenario: Request exceeds the agreed limit
- **WHEN** the declaration is ambiguous or larger than the approved bound
- **THEN** reject and close before allocating the body or calling the provider, without dispatching trailing bytes

### Requirement: Attempt isolation and cleanup
The receiver SHALL discard stale decisions and cancel denied, expired or disconnected attempts exactly once without exposing secrets in diagnostics.

#### Scenario: A delayed decision races a reconnect
- **WHEN** the old owner disconnects or times out and a new session reuses its connection number before the prior grant arrives
- **THEN** the new owner remains unauthorized, the old attempt is cleaned up once and unrelated sessions remain usable

#### Scenario: Denial or expiry
- **WHEN** a provider rejects admission or an existing grant expires while paused
- **THEN** stop the affected session, discard pending effects and emit no further output for that owner

### Requirement: Report terminal prompt lifetime without secrets

Native modes SHALL emit only the fixed lines `openplayd: pairing: PIN shown` and `openplayd: pairing: ended` on stderr for prompt visibility. Keep PIN digits on terminal stdout only. Expose equivalent payload-free events to Rust callers. Never include identifiers, addresses or secrets in these events.

#### Scenario: Prompt closes on setup or cancellation
- **WHEN** a connection displays a PIN, even if requested repeatedly
- **THEN** emit one shown event for that prompt and exactly one end when setup consumes the PIN, authorization fails, the attempt times out or the connection leaves, without waiting for media teardown
- **AND** keep independent attempts balanced and emit neither event for a connection without a prompt

#### Verification

Run `cargo test --locked --test control` and `cargo test --locked --test sessions` for regressions. For [9.1](../../tasks.md), run `cargo test --locked --features pairing --test pairing` and `cargo test --locked --features discovery,pairing --test native`. The first uses a deterministic clock and synthetic callbacks, the second real sockets and short real deadlines. Cover exact size and one byte over, completion just before and at timeout, two simultaneous owners, cancellation and reconnect. Assert allocation and cleanup counts and absence of canary provider data from captured logs.
