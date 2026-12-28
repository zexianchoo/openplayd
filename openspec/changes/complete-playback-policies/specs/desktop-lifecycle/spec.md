## ADDED Requirements

### Requirement: Window lifetime and desktop inhibition follow explicit policy
A supporting backend SHALL expose separate normal-stop retention, offline-reset last-frame and screensaver policies. Display policy SHALL NOT outlive receiver shutdown or leak content between owners. Headless use SHALL NOT require desktop services.

#### Scenario: Normal stop versus offline reset
- **WHEN** an owner stops normally or expires offline
- **THEN** the normal-stop policy closes or retains the surface as configured. On offline reset the last frame may be retained only if requested, and no-freeze clears it. No prior pixels survive a change of owner and session resources are released regardless of surface reuse

#### Scenario: Inhibition scopes
- **WHEN** inhibition is disabled, video-only, or receiver-lifetime
- **THEN** the backend holds zero leases, one lease only while showing video, or one lease for the active receiver lifetime respectively. Music alone never acquires a video-only lease

#### Scenario: Unsupported backend or crash
- **WHEN** inhibition is unavailable, a sink fails or shutdown races reconfiguration
- **THEN** unsupported policy is reported rather than claimed. Every acquired lease is released once at the end of its scope, and shutdown closes retained surfaces without changing system defaults

#### Verification
For [14.4](../../tasks.md) use mock surface IDs and an inhibitor counter. Exercise normal stop, reset, takeover, failed open and shutdown. Assert zero leases and surfaces afterwards. On authorized lab desktops compare -nc, -nofreeze and -scrsv 0/1/2 with the pinned build and verify restoration. Mark unsupported desktop services blocked.
