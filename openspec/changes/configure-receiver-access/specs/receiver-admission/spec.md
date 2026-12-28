## ADDED Requirements

### Requirement: Apply device filters before access challenges (12.4)

The library SHALL accumulate repeated `-allow` and `-block` device IDs. Match exact IDs. Block always wins. With `-restrict`, require an allow match even for registered senders. Without restriction or after `-restrict no`, an allow list alone SHALL NOT exclude other senders. Passing a filter never replaces authentication.

#### Scenario: Restriction removed

- **WHEN** a nonlisted sender connects after restriction is disabled
- **THEN** it proceeds to the configured authentication policy.

#### Scenario: Conflicting entries

- **WHEN** a registered sender appears in both lists or misses a required allow entry
- **THEN** deny before prompting, opening media or changing trust.

### Requirement: Separate password challenges from PIN registration

The library SHALL apply the last `-pw` or `-pin` mode selected, with neither extra challenge by default. `-pw value` requires a fixed password of at least four bytes. Bare `-pw` generates a random code per connection. Both require proof on every connection, not enrollment.

#### Scenario: Password reconnect

- **WHEN** a sender reconnects under bare `-pw`
- **THEN** generate another challenge even for an enrolled sender.

### Requirement: Verify PIN enrollment

`-pin` SHALL use a random four-digit enrollment PIN or a fixed value from 0000 through 9999. Only verified returning peers may skip enrollment. Durable registration and receiver keys SHALL use M10 11.1, never a parallel store. Deliver generated codes only through a private operator callback or CLI terminal.

#### Scenario: Verified return

- **WHEN** a sender completes PIN enrollment with durable registration and verifies again after restart
- **THEN** accept without another enrollment prompt, but require fresh password proof if policy switches to password mode.

#### Scenario: Failed proof or lost trust

- **WHEN** a challenge is wrong or expired, a registration is revoked or verification is unavailable
- **THEN** grant no session on that evidence and create no trust record. Require successful fresh authorization before admission.

#### T11 verification

- Offline: inject deterministic challenges, a clock and test trust provider. Connect twice per fixed and random mode. Expect two password proofs, two random draws for bare `-pw`, and one PIN enrollment across a verified restart. Reverse flag order and verify the last mode. Try blocked, unlisted under restriction, revoked, expired and incorrect cases. Expect zero unauthorized sessions or writes. Reject short passwords and PINs above 9999 before bind.
- Reference: compare v1.73.7 prompt counts, both override orders, exact list decisions and return behavior with registration enabled. Never record credentials.
- Device: check correct and incorrect responses, reconnect, restart, forget and re-enroll. Verify a newly blocked returning sender cannot start media. Distinguish cached sender responses from receiver proof requirements.
