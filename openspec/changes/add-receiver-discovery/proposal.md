## Why

A localhost probe cannot verify whether a second device can locate openplayd. An opt-in LAN test mode lets us verify discovery before building device sessions.

## What Changes

- Add explicit interface selection and DNS-SD registration.
- Publish only the active endpoint and implemented capabilities. Withdraw on shutdown.
- Preserve loopback defaults. Pairing, screen mirroring and media playback remain out of scope.

## Capabilities

### New Capabilities
- `receiver-discovery`: opt-in LAN visibility and service lifecycle.

### Modified Capabilities
None. Default RTSP behavior is unchanged.

## Impact

Adds a CLI mode, a discovery adapter, multicast traffic when enabled, and LAN acceptance tests. Review new crate licenses for GPL compatibility.
