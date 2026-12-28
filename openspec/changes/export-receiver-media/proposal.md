## Why

M14 proposes explicit output choices for owned clear media without making reception permission to save or retransmit it. See [experimental Unix paths](usage.md) and [offline evidence](evidence.md). T14 qualification remains open.

## What Changes

Expose independent, default-off exports in the public Rust library and map them in the standalone CLI. Keep direct HLS, protected media and remote-control actions out of scope.

## Capabilities

### New Capabilities

- `receiver-mp4-recording`: finalize numbered mirror or audio-only recordings.
- `receiver-stream-dumps`: rotate raw diagnostic streams independently.
- `receiver-rtp-forwarding`: send selected streams to explicit sinks.
- `receiver-private-sidecars`: extend M10 with private artwork, text and DACP files.

## Impact

[Parent roadmap](../migrate-uxplay-to-rust/parity.md) · [T14](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [audio #5](https://github.com/zexianchoo/openplayd/issues/5) · [output #6](https://github.com/zexianchoo/openplayd/issues/6) · [release #8](https://github.com/zexianchoo/openplayd/issues/8).

Requires authorized session events, negotiated formats and [M10](../add-receiver-parity/tasks.md) audio and artwork inputs. No change to default listening or discovery.
