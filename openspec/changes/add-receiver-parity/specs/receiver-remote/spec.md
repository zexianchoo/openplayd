## ADDED Requirements

### Requirement: Playback does not depend on the remote
The receiver SHALL accept and sustain authorized playback without AOC Media, the Sean TV controller or a connected local status client. It SHALL keep the optional [v1 interface](../../design.md#proposed-dell-controller-boundary-v1) outside the media delivery path.

#### Scenario: Close and reopen the remote
- **WHEN** a sender starts with no remote connected, the remote attaches and closes, and the agent disconnects while the sender continues
- **THEN** the same playback session continues without a pause, stop, gain change, timeline reset or new pairing prompt
- **AND** reopening the remote displays a fresh snapshot without replaying old commands

#### Scenario: Reader stops responding
- **WHEN** a local client stops reading or sends an oversized or malformed request
- **THEN** the receiver closes that request within two seconds without blocking media delivery or other owners

### Requirement: Truthful, optional controls
The receiver SHALL supply bounded, owner-scoped status to the authorized local agent only. It SHALL expose only operations proven safe for the active route. The integration SHALL preserve legacy UxPlay operation when no socket is configured and SHALL NOT treat a failed configured socket as a ready or idle receiver.

#### Scenario: Music, video and trust each have a distinct presentation
- **WHEN** the authenticated operator inspects a supported capability
- **THEN** music reports audio-only mode, optional consented track text and a separate read-only sender level, video distinguishes available, requested and applied profiles, and remembered senders expose only local labels and opaque handles
- **AND** an absent capability offers no control and no PIN, credential or raw cover bytes cross the v1 interface

#### Scenario: Stale remote action
- **WHEN** a command targets a previous session, a forgotten registration or an action absent from the current control list
- **THEN** it is refused without affecting the current sender, and an applied operation returns fresh state rather than optimistic success

#### Scenario: Missing status
- **WHEN** a configured receiver becomes unreachable while the service still runs
- **THEN** the agent reports unavailable, removes stale actions and waits for fresh status before offering controls again, without switching receivers

#### Verification
For [11.6](../../tasks.md), run the companion agent against the receiver on a temporary private socket using owned loopback inputs and in-memory outputs. Compare both implementations against the shared JSON examples. Start without an agent, attach and disconnect it, stall a reader, switch senders and replay a stale command. Check continuous sample and frame markers, unchanged owner and gain during remote loss, and zero commands applied to the wrong owner. Test legacy operation separately with the socket setting absent.

For T10, repeat with a real iPhone and the Dell for music, mirroring and direct video separately. Close only the remote while keeping the sending app active. Check uninterrupted sound or picture as applicable, correct current information after reopening and no stale cover on a route change. Log missing sender support as unverified. Mock fixtures alone cannot pass this check.
