## ADDED Requirements

### Requirement: Sequential L16 publication
The local receiver SHALL serve one connection by default. An explicit L16 session count from 1 through 1000 MAY reuse the listener for consecutive publishers with fresh state. Failed publication SHALL terminate the process with a nonzero exit status.

#### Scenario: Consecutive senders
- **WHEN** `python3 scripts/soak_ingress.py` supplies 100 publishers, each resetting its sequence and timestamp
- **THEN** the receiver emits all 100 markers exactly once in order, closes each session within two seconds and exits after the last publisher

#### Scenario: Invalid repeat mode
- **WHEN** a session count is zero, too large, not decimal or specified for H.264
- **THEN** the CLI rejects it before binding
