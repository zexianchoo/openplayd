## 1. [Clear ingress](specs/clear-ingress/spec.md)
- [x] 1.1 Wire control to session lifecycle and bounded clear audio and video delivery. Verify sample and decoded-frame fidelity with a separate publisher.

## 2. [Combined qualification](specs/combined-qualification/spec.md)
- [ ] 2.1 Check combined features, tests, CLI defaults, shutdown and native CI. Record unsupported cases in COMPATIBILITY.md.

## Progress

Initial integration `f3f08dd`: all original branches combined, default T0 process comparison and discovery-feature test suite passed on macOS. Original milestone evidence reflects the individual branch at the time of measurement.

`cargo test --locked --test ingress` exercises 100 fresh socket sessions and six refusal paths. `python3 scripts/check_ingress.py` matched 176,400 PCM bytes and 864,000 decoded YUV bytes on macOS arm64 with FFmpeg. These are clear local streams, not Apple device trials.
