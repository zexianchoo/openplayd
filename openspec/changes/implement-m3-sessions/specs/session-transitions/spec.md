## ADDED Requirements

### Requirement: Serialized lifecycle
The registry SHALL accept one owner per connection up to its configured limit. The reducer SHALL reject invalid transitions without changing state or emitting an effect.

#### Scenario: Authorized lifecycle
- **WHEN** a connected owner authorizes, receives a live grant, then starts, pauses and resumes
- **THEN** its states are Authorizing, Ready, Streaming, Paused and Streaming in order

[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) · [Task 4.1](../../../migrate-uxplay-to-rust/tasks.md#4-m3-session-lifecycle) · [T3](../../../migrate-uxplay-to-rust/testing.md#t3-synthetic-sessions) · [Evidence](../../evidence.md)

Run `cargo test --locked --lib session` for all 7 × 13 state/event pairs and `cargo test --locked --test sessions` for the registry scenarios. Expect no failures, stale effects or duplicate cleanup.

#### Scenario: Invalid start or admission
- **WHEN** an owner starts before Ready or admission would duplicate a connection or exceed the limit
- **THEN** the operation returns a typed error and existing owners and their effects remain unchanged

### Requirement: Bounded generation-scoped effects
Each owner SHALL queue at most 16 effects and 16 KiB of owned payload. Flush SHALL advance its generation and replace pending effects with a reset. The registry SHALL discard and count completions from a different incarnation or generation.

#### Scenario: Flush with two senders
- **WHEN** two streaming owners have queued data and one flushes before an old completion arrives
- **THEN** only the flushing owner receives a reset, the old completion is ignored and the other owner retains its own bytes

#### Scenario: Reused connection key
- **WHEN** an old ticket completes after reconnection or registry restart with the same numeric key
- **THEN** no payload or state change reaches the replacement session

#### Scenario: Exhausted effect budget
- **WHEN** another effect would exceed either limit
- **THEN** the owner rejects it without committing the transition and still accepts flush or stop

### Requirement: Ordered shutdown
The registry SHALL discard queued work and attempt reader cancellation, write unblocking, output stop and worker joins in that order exactly once per owner before releasing its slot.

#### Scenario: Startup EOF and duplicate stop
- **WHEN** EOF interrupts authorization and duplicate stops arrive after slot reuse
- **THEN** the original owner is cleaned up once and the replacement remains connected

#### Scenario: Shutdown hook fails
- **WHEN** a cleanup hook returns an error during registry shutdown
- **THEN** all remaining phases and owners are attempted, the first error is reported and a second shutdown does not repeat cleanup
