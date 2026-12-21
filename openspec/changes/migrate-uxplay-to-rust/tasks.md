## 1. M0 Reference and configuration
- [x] 1.1 Pin the upstream release and map source responsibilities to Rust modules.
- [ ] 1.2 Record reference build, CLI defaults and per-file license ledger. Add sanitized fixture manifest and comparison runner.
- [ ] 1.3 Extract configuration and diagnostics, then pass T0 including restart.

## 2. M1 Transport
- [ ] 2.1 Introduce checked byte readers, injectable chunk reader and bounded framing. Preserve the current bodyless contract.
- [ ] 2.2 Split request, response and dispatch. Add T1 segmentation replay and review upstream differences.
- [ ] 2.3 Propose explicit body size limits and allowed methods before accepting any payloads.

## 3. M2 Discovery
- [ ] 3.1 Complete the linked discovery change and attach T2 second-host evidence.

## 4. M3 Session lifecycle
- [ ] 4.1 Add typed events, state transition table, session registry and shutdown coordinator.
- [ ] 4.2 Add authorization provider boundary and denial fixtures. Review provider provenance and pass T3 before enabling any real provider.

## 5. M4 Audio
- [x] 5.1 Implement virtual clock, timestamp conversion, reorder window and flush logic. [Spec](../implement-m4-audio/specs/audio-clock-reordering/spec.md) · [Evidence](../implement-m4-audio/tasks.md#51-clock-and-reordering)
- [x] 5.2 Deliver synthetic audio to a null sink and pass T4 loss and wrap cases. [Spec](../implement-m4-audio/specs/audio-null-output/spec.md) · [Evidence](../implement-m4-audio/tasks.md#52-null-output)

[M4 task contracts and evidence](../implement-m4-audio/tasks.md) cover the isolated library under [T4](testing.md#t4-headless-audio). Session integration awaits [M3 #4](https://github.com/zexianchoo/openplayd/issues/4).

## 6. M5 Video and output
- [ ] 6.1 Add format events, clear-frame reassembly, queue limits and reset handling.
- [ ] 6.2 Integrate optional renderer and collect T5 timing, stall and teardown evidence.

## 7. M6 HLS
- [ ] 7.1 Implement per-session playlist storage, language selection and request cancellation.
- [ ] 7.2 Add acknowledged seek, rate and stop operations. Pass T6 with local fixtures.

## 8. M7 Release
- [ ] 8.1 Run T7 soak and per-platform sender matrix. Document unsupported combinations.
- [ ] 8.2 Review provenance and distribution notices, validate rollback, publish compatibility report before promoting features.
