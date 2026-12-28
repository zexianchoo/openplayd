## Decisions

The public Rust library owns typed output settings, capability checks, session clocks, gain and bounded status events. The standalone CLI translates operator options and displays sanitized results. Switches below name [UxPlay v1.73.7 controls](../migrate-uxplay-to-rust/parity.md), not promised CLI spellings. Document each mapping and test both entry points.

Validate before advertising a profile. Resolve only trusted local components and bounded properties, never sender-provided pipelines. Distinguish automatic selection, explicit selection, a null sink for testing and a suppressed stream. Keep native backends optional. On partial startup or sink loss, cancel pending writes, release both branches and retire the session generation before reuse. Never log media, raw reports, identifiers or device paths.

Start with virtual clocks, in-memory sinks and a fixture component registry. Integrate M10 11.2 for standalone music, 11.4 for volume ownership and 11.5 for transforms, codec checks and timing. Apply each offset and gain once. Keep M10's unity ceiling even though the reference accepts positive upper gain. Record clipped gain and any readback differences as differences, not matches.

## T12 evidence

Use the [differential protocol](../migrate-uxplay-to-rust/testing.md#differential-replay-protocol-planned) with the [pinned parser](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp) and its audio and video renderers. For each task record revisions, commands, build options, OS, selected and actual backend, fixture, expected and observed values and blockers. Keep offline, pinned reference and physical runs separate. Use owned clear media. Repeat device cases on iPhone, iPad and Mac for each claimed route and platform. Missing hardware or unsupported combinations remain open.
