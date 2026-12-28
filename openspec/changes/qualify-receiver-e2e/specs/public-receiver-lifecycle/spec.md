## ADDED Requirements

### Requirement: Host a receiver without the CLI
The public Rust library SHALL support validated configuration, explicit start, effective capabilities, typed session outcomes and bounded shutdown without requiring a process-global signal handler, terminal or environment changes. The shipped CLI SHALL use that same lifecycle for shared behavior.

#### Scenario: Construction and explicit start
- **WHEN** a separate Cargo package constructs two receivers with independent configuration and starts one
- **THEN** construction has no network, storage or output side effects and only the started receiver binds its configured endpoints

#### Scenario: Failure isolation
- **WHEN** the second instance cannot bind or initialize a selected sink
- **THEN** the caller receives a typed error, partial resources are released and the first instance remains usable

#### Scenario: Shutdown during backpressure
- **WHEN** an owner stops a receiver with a blocked sink and then starts it again
- **THEN** within two seconds its workers and resources are released, the same ports can be reused and no prior output resumes

#### Verification
For [16.1](../../tasks.md), run [the consumer and CLI checks](../../runbook.md#entry-points) with public exports only. Compare sanitized session transitions, capabilities and resource counts, including noninteractive failure.
