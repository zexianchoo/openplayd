## ADDED Requirements

### Requirement: Per-session authorization
After `Authorize`, the registry SHALL poll the session's nonblocking `Provider` on monotonic `advance_to` calls. Only a `Granted` decision observed before both the attempt deadline and `expires_at` SHALL permit `Ready`.

#### Scenario: Pending attempt succeeds before the deadline
- **WHEN** a pending provider returns an unexpired grant before timeout
- **THEN** the session enters `Ready` without emitting output and subsequent `Start`, `Pause` and `Resume` effects retain command order

Expect each command to pass one test. These fixtures exercise policy only. A real provider requires provenance review and a new T3 run before activation.

[Issue #4](https://github.com/zexianchoo/openplayd/issues/4) · [Task 4.2](../../../migrate-uxplay-to-rust/tasks.md#4-m3-session-lifecycle) · [T3](../../../migrate-uxplay-to-rust/testing.md#t3-synthetic-sessions) · [Evidence](../../evidence.md)

Run `cargo test --locked --test sessions pending_grant_before_deadline_permits_ordered_effects -- --exact`.

#### Scenario: Authorization fails or times out
- **WHEN** the provider denies access, returns an expired grant or first offers a grant at the deadline
- **THEN** the registry cleans up that session once without allocating output and leaves the other streaming session unchanged

Run `cargo test --locked --test sessions denied_and_timed_out_sessions_cannot_request_output -- --exact`.

### Requirement: Grant expiry
The registry SHALL close the owner and discard queued effects when monotonic time reaches the grant's expiry, even while paused.

#### Scenario: Paused grant expires
- **WHEN** the clock advances from before expiry to `expires_at` while paused
- **THEN** the registry removes the session, performs cleanup once and returns no queued effect

Run `cargo test --locked --test sessions grant_expiry_cancels_queued_work_even_when_paused -- --exact`.
