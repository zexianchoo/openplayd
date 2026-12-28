## ADDED Requirements

### Requirement: Remember trust, not authorization
With persistence explicitly enabled, the receiver SHALL retain its provider-managed identity and up to 64 verified sender registrations across restarts for enabled native media routes. It SHALL verify a fresh connection with the reviewed M8 provider before granting access. A device name, network address or claimed identifier alone SHALL NOT confer trust.

#### Scenario: A registered sender returns
- **WHEN** first-time PIN pairing succeeds, registration commits, and the same sender proves its identity after a receiver restart
- **THEN** it receives a new session grant without a new PIN, and no former streams or session keys resume

#### Scenario: Unknown or different identity
- **WHEN** an unregistered sender uses a familiar name or a previous sender's identifier with different credentials
- **THEN** it has no media access without fresh pairing, and a failed attempt cannot replace the trusted record

#### Scenario: Ephemeral operation
- **WHEN** the operator omits persistence
- **THEN** the receiver neither reads nor writes registrations on disk and retains no trust across process restarts

### Requirement: Private, revocable registration store
The receiver SHALL protect identity material with owner-only access and atomically update registrations. It SHALL provide operator-only list, forget-one and forget-all operations using opaque local handles. It SHALL NOT persist PINs, session keys or grants, or include secrets or sender details in logs.

#### Scenario: Service restart after a software upgrade
- **WHEN** a new receiver version opens the existing private registration store and protected identity
- **THEN** it restores the same receiver identity and registrations from the store described in the [implementation plan](../../design.md#111-pair-once-verify-on-every-connection)
- **AND** if the protected identity is missing it refuses persistent startup rather than generating a replacement for existing registrations

#### Scenario: Forget a sender during playback
- **WHEN** the operator successfully revokes a registration
- **THEN** its active grant ends, its output stops within two seconds and delayed decisions cannot restore access, including after restart
- **AND** unrelated registrations remain valid unless the operator selected forget-all

#### Scenario: Unsafe or unavailable store
- **WHEN** the configured store is corrupt, has unsafe permissions or cannot be opened securely
- **THEN** startup fails before advertisement without replacing the identity, resetting trust or silently changing policy

#### Scenario: Failed enrollment
- **WHEN** the store is full or an update fails before commit
- **THEN** no durable success is reported, prior records survive and no sender is silently evicted

#### Scenario: Enrollment races a forget
- **WHEN** an operator forgets all after the sender prepares M5 but before the receiver commits it
- **THEN** the stale exchange earns neither the M6 success response nor a registration or grant, even if that PIN proof was valid

#### Scenario: Separate operator process
- **WHEN** another authorized opener commits forget-one while the sender's encrypted connection is idle
- **THEN** the receiver detects removal without waiting for another sender request, closes that connection and preserves unrelated active registrations

#### Scenario: Wrong protected material or edited registration
- **WHEN** the credential provider supplies the wrong receiver or registry key or someone changes a registration in otherwise valid JSON
- **THEN** refuse the store without repairing, replacing or advertising it

#### Verification
For [11.1](../../tasks.md), use independent simulated senders and a temporary private store. Restart between enroll, verify, revoke and reverify. Interrupt a write, race a late grant against revocation, test the 65th registration and check diagnostics for canaries. Repeat with persistence disabled. Under T10, separately pair an iPhone and a Mac, restart the receiver, reconnect without a PIN, forget one, then both. Require fresh pairing only for forgotten senders.

See [offline commands, storage boundaries and pending qualifications](../../trust.md#evidence).
