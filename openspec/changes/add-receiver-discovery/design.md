## Context

The Rust binary binds a fixed loopback address. A registration owner should manage multicast records separately from client threads.

## Goals / Non-Goals

Resolve a receiver from a second host. DNS-SD visibility does not imply visibility in a phone mirroring picker. Sessions, synchronization and rendering are later milestones.

## Decisions

- Require `--advertise --bind <local-ip:port>` together. Reject wildcard, loopback and nonlocal addresses in this mode rather than guessing the interface.
- Bind first, then use the actual listener address and port to register `_airplay._tcp.local.`. Prefer a portable Rust backend with interface scoping over shelling out to platform commands.
- Use one registration guard per listener. Unregister before closing on graceful shutdown. Fail startup on registration failure rather than silently changing interfaces.

## Risks / Trade-offs

An unauthenticated listener exposes control requests on a LAN. Document trusted networks only. Multicast may be blocked, so verify registration and TCP reachability separately. Caches may delay removal.

## Migration Plan

Default behavior needs no migration. Roll back by removing both flags and restarting. Test with a mock registrar in CI and a separate LAN host before declaring support.
