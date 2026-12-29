## M18 Opt-in AirPlay PIN

M18 · [release #8](https://github.com/zexianchoo/openplayd/issues/8) · [parent 19](../migrate-uxplay-to-rust/tasks.md) · [T18](../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

- [ ] 19.1 [Select the PIN policy explicitly](specs/airplay-pin-policy/spec.md)
- [ ] 19.2 [Isolate guest playback from trusted pairing](specs/airplay-guest-session/spec.md)

## Evidence

Not implemented. The current [M8 provider review](../implement-m8-pairing/provider-review.md#conditions-for-m8) does not approve guest sessions. The December 29, 2026 iPhone mirror check used a PIN and silent output. It does not satisfy T18.
