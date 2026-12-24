## ADDED Requirements

### Requirement: Independent native authorization evidence
Each supported sender and receiver combination SHALL demonstrate pairing and reconnection on authorized hardware. Discovery, an OPTIONS response, synthetic grants and browser playback SHALL NOT count as pairing.

#### Scenario: First pair and reconnect
- **WHEN** a tester selects the receiver on a previously unpaired sender, completes native authorization, disconnects and reconnects
- **THEN** record sender and receiver confirmation for each successful attempt, distinct session lifetimes and cleanup within two seconds of stop
- **AND** require a fresh authorization decision on reconnect without reusing the old grant

#### Scenario: Cancelled or unavailable pairing
- **WHEN** a tester cancels a pending prompt or the requested provider mode is unavailable
- **THEN** no session reaches Ready or allocates output for that attempt, and a later supported attempt can start cleanly
- **AND** an unavailable or unobservable route remains blocked rather than passing on discovery alone

#### Verification

For [9.2](../../tasks.md), verify T2 first. On a trusted network use an independent iPhone and Mac in separate runs. Start with a fresh test identity, cancel once, repeat to completion, stop, reconnect and stop again. Compare with the pinned UxPlay build in a separate run using the same sender. Record revision, OS versions, sender model, provider version, outcomes and stop times using the [evidence template](../../../migrate-uxplay-to-rust/testing.md#evidence-record-one-per-case). Omit identifiers, prompts, codes, credentials and raw captures. Record any reference difference or unavailable comparison. Do not infer mirroring or direct YouTube support.
