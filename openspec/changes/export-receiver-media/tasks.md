## 15. M14 receiver media export

[Parent tasks](../migrate-uxplay-to-rust/tasks.md) · [T14](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [issues](proposal.md#impact)

- [ ] 15.1 [MP4 recording](specs/receiver-mp4-recording/spec.md): qualify muxing, rollover, finalization and HLS exclusion.
- [ ] 15.2 [Stream dumps](specs/receiver-stream-dumps/spec.md): compare packet bytes, rotation and limits.
- [ ] 15.3 [RTP forwarding](specs/receiver-rtp-forwarding/spec.md): verify selected destinations, payloads and cancellation.
- [ ] 15.4 [Private sidecars](specs/receiver-private-sidecars/spec.md): extend M10 and verify replacement, permissions and expiry.

Each item requires library and CLI coverage plus separate reference and device records under the [verification protocol](design.md#verification-protocol). Reference and devices pending. See [offline evidence](evidence.md).
