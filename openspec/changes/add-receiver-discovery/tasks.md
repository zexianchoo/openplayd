## 1. Configuration and transport

- [ ] 1.1 Test default loopback mode and reject incomplete or unsafe LAN options.
- [ ] 1.2 Add explicit interface selection and bind before publishing.

## 2. Discovery lifecycle

- [ ] 2.1 Evaluate backend licensing and interface scoping on all target platforms.
- [ ] 2.2 Add a registrar adapter and verify records with a fake backend.
- [ ] 2.3 Test bind failure, registration failure and graceful withdrawal.

## 3. Acceptance

- [ ] 3.1 Run formatting, Clippy and tests on Linux, macOS and Windows.
- [ ] 3.2 Resolve the service and complete an OPTIONS exchange from a second LAN host. Record OS, interface, result and shutdown behavior.
- [ ] 3.3 Document trusted-network usage and distinguish discovery from media support.
