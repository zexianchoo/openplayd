# UxPlay feature parity roadmap

The target is all supported behavior in [UxPlay v1.73.7](https://github.com/FDH2/UxPlay/releases/tag/v1.73.7), not just screen mirroring or the five [M10 tasks](../add-receiver-parity/tasks.md). The public Rust library implements receiver behavior. The CLI uses that library and owns process configuration. Match observable behavior, not C internals. A different switch spelling needs a documented mapping.

## Baseline inventory

Source: [pinned help and parser](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp#L863-L969), [manual](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.1) and [reference record](reference.md). The rows group options by behavior. They are **open work**, not a compatibility claim. Current observations refer to `8887ae6`. See [actual results](../../../COMPATIBILITY.md).

| Area | Upstream controls or behavior | Remaining acceptance work |
| --- | --- | --- |
| Library and CLI | Startup, shutdown, `-rc`, `-h`, `-v`, `-d` | Expose an end-to-end public receiver lifecycle, test it from another crate, match startup file precedence, help, version and safe diagnostics. |
| Discovery and ports | DNS-SD, `-n`, `-nh`, `-m`, `-p`, `-ble` | Basic advertisement exists. Verify name and identity policies, explicit TCP/UDP ranges, concurrent instances, withdrawal and alternative BLE beacon discovery. |
| Pairing and access | `-pin`, `-reg`, `-key`, `-pw`, `-restrict`, `-allow`, `-block` | PIN pairing is experimental. Add restart-safe registrations, fixed and changing access policies, password and allow/block rules. Prove acceptance, rejection and revocation on real senders. |
| Mirroring | H.264, AAC-ELD, extended display, rotation, reconnect | One short Mac trial is not physical qualification. Verify iPhone, iPad and Mac behavior, synchronized output, sender transitions, interruptions and long runs. |
| Music and track data | Audio-only ALAC, `-ca`, `-md` | Receive lossless music without mirroring. Check cover display, optional artwork and text file export, missing art and track changes. |
| Audio output | `-as`, `-a`, `-al`, `-async`, `-vsync`, `-vol`, `-db`, `-taper` | Sound sink selection is partial. Verify audio/video suppression, latency reporting, clock and delay selection, native volume read/write, mute, initial level, scaling and taper. |
| Video profiles | `-s`, `-fps`, `-h265`, `-fs`, `-o`, `-f`, `-r`, `-FPSdata` | Move beyond fixed defaults. Test HEVC/4K, refresh and frame caps, full screen, overscan, transforms and sender performance reports independently. |
| Rendering | `-avdec`, `-vp`, `-vd`, `-vc`, `-vs`, `-v4l2`, `-bt709`, `-srgb` | Qualify software and hardware decoding, parser, converter and sink selection, color handling and headless modes. A library-only GStreamer test is not a working end-user pipeline. |
| Direct video | `-hls`, `-lang` | Simulated HLS playback exists. Verify native YouTube AirPlay, seek, stop, clip replacement, recovery, player selection and audio language preference or original audio. Local playlist tests do not establish sender behavior. |
| Session and desktop policy | `-reset`, `-nohold`, `-nofreeze`, `-nc`, `-scrsv` | Verify idle reset, sender takeover, retained or closed window, last-frame policy and platform screensaver inhibition with cleanup on failure. |
| Recording and diagnostics | `-mp4`, `-vdmp`, `-admp` | Plan opt-in recording of owned clear mirror and audio sessions, not HLS. Check file rotation, format changes, safe paths, disk errors, finalization and separate stream dumps. |
| External outputs | `-vrtp`, `-artp`, `-dacp` | Qualify explicit audio/video forwarding to selected sinks and protected local export of playback-control information. Never expose identifiers in logs. |
| Platform coverage | Linux, macOS, Windows, FreeBSD and supported hardware backends | Track build, discovery, device playback and backend-specific limitations separately. A hosted build cannot qualify a physical decoder or display. |

## How to close a gap

1. Before implementation, map the behavior to a numbered OpenSpec task, supported platforms and a reference scenario. Start with an independent Rust caller and headless fixtures. Keep the CLI a consumer of the same library. Validate CLI-only policy separately.
2. Compare against the pinned release using the [differential protocol](testing.md#differential-replay-protocol-planned). Record revision, feature flags, output backend, expected and observed behavior, device results and limitations. Do not advertise missing capabilities.
3. Separate not implemented, implemented but unverified, matched and intentional differences. A difference is not a match. Keep full parity open while any supported behavior lacks matching evidence. Features outside the reference do not close gaps.
4. When advancing the baseline, compare the release notes, help, manual, configuration and default sender behavior. Add new rows before changing the pin. Keep experimental upstream work separate from stable requirements.
