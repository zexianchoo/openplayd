# M14 offline evidence, 2026-12-28

Issues #5, #6, #8. Independent Rust implementation on c120b0d, macOS 27.3 arm64, Rust 1.100.1, one build job. Synthetic only. No pinned UxPlay comparison or physical senders, no device or compatibility claims. Keep checklist items open.

## 15.1 mux component

Run `cargo test --locked --test export -- --include-ignored` with FFmpeg 8.0, libx264 and ffprobe. Initial API test failed on missing module. Both normal tests passed and the same external Rust test consumer linked against Cargo's rlib passed all three including the manual decode. Generated two-second 128x96 test pattern + sine and stereo ALAC sine: 60 H.264 pictures and AAC, then only ALAC, track durations within 50 ms, null decode to EOF without errors. Also tested stale generation, denied, protected and HLS exclusion, traversal, private mode, collisions and symlink, and exhaustion of the byte budget writing the second trailer (not a real disk-full fault). Never overwrites a collision. No new dependencies.

Unix only. The public synchronous muxer accepts trusted negotiated decoder configs and coded units, aligned starts, 44.1 kHz stereo and decode-order pictures without B-frame reordering. 1 MiB/unit, 250000 samples/track, default 256 MiB and 32 files/output. Use an operator-exclusive local 0700 directory with no symlink components. Explicit finish publishes, dropping cancels. Not yet receiver/CLI evidence. HEVC and ELD decode not verified here.

## 15.2 dump component

`cargo test --locked --test export dump` reproduces two external consumer tests. Red on missing API then passed against the default Rust library. Five AAC and five ALAC packets with count three, two SPS-led groups of six NALs with count four and without count, unknown audio suffix, invalid count, stale generation and insufficient remaining space on file two. Exact bytes including Annex B start codes, no rotation on count alone, no partial second file. Synthetic byte budget rather than OS short write. Receiver tap and CLI checked separately.

## 15.3 loopback component

`cargo test --locked --test export rtp` (all three passed via discovery,mirroring). Independent collectors check 44100 sample pairs, 30 synthetic fragmented NALs for each codec, marker, timestamp, PT, packet sequence, audio budget exhaustion, observer isolation and a second of silence. These byte fixtures are not decodable picture evidence. Dynamic PT 96..127, fixed 1200-byte datagram cap, numeric loopback UDP only, no RTCP. Clear payloads are readable by local listeners.

## 15.1 to 15.3 receiver integration

[Operator and API usage](usage.md). `cargo test --offline --locked -j1 --features discovery,mirroring --test export --test native --bin openplayd`: 11 binary tests (including the suffix parser), seven normal external export tests, and paired synthetic `owned_clear_exports_follow_admission_and_finish_before_teardown_reply` passed. Verified no early files, expected H.264 NALs on a loopback observer, committed elementary bytes and a finalized movie trailer before the teardown reply. The paired smoke fixture is structural, not a decodable picture. The independent muxer test covers real decode. The actual advertising/player CLI was not started. Audio-only receiver hookup depends on M10 integration. No timing qualification under build contention.

## 15.4 private snapshots and paired DACP

`cargo test --offline --locked -j1 --features discovery,mirroring --test export --test native --bin openplayd --lib -- export control_fields dump:: sidecar:: rtp:: recording_ trailer_`: 14/14 scoped cases passed, including all seven nonempty sidecar selections, synthetic transparent PNG and two tracks, latest pending asynchronous replacement, 0600 permissions, expiry, stale order, symlink substitution, malformed and oversize input. The paired receiver wrote synthetic control lines on the authorized route and removed the file before replying to teardown. Header retention is off unless the operator selected DACP. No calls to remote controllers. Default Clippy initially flagged a constant chunk-size loop, replaced with `as_chunks_mut`. The strict default all-target recheck passed on adbd48d. All 23 OpenSpec items and the 74-component map passed. No test used real home files.

The synchronous API receives artwork already validated by M10. Music and Artwork are on separate branches. The integration-only diff is not standalone build or live CLI evidence. Full CLI player/advertising, controlled OS storage stalls, actual disk-full, upstream reference and hardware checks are not claimed.

## 15.3 real codec and worker follow-up

`cargo test --offline --locked -j1 --test export -- --include-ignored` passed 13/13, including the earlier MP4 decode, both sidecar APIs and 30 generated pictures for each of libx264 and libx265. Test source: FFmpeg 8.0 testsrc2 at 160x96, 30 fps, 1 s, no B frames. After loopback UDP each reconstructed NAL matched exactly including parameter sets, both codecs fragmented, each frame ended with one marker at 3000-tick spacing, and each depayloaded stream decoded to 30 full raw YUV420 frames. Also checked that an oversized first unit wakes the failed worker even with an empty queue, without waiting for teardown. This does not enable HEVC on the native mirror route.

The earlier complete scoped invocation on the paired integration checkpoint finished 23/23 native tests, 11/11 binary tests and seven external export cases, excluding the then-manual MP4 test. No complete unfiltered repository suite or hardware checks were run under shared host limits.

## 15.3 UxPlay test receivers, 2026-12-29

Source: FDH2/UxPlay v1.73.7, [README.txt, -vrtp and -artp](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/README.txt#L1363-L1401). The pinned tree does not ship an automated playback suite. We adapted the documented GStreamer receivers for a reproducible, silent test. No production dependency or output device is required.

Run `cargo test --locked --test export uxplay_receiver_recipes -- --ignored` on Unix with FFmpeg (libx264 and libx265) and `gst-launch-1.0` (RTP, parsers, converters and libav). [The test](../../../tests/export/rtp.rs) receives the library's actual PT 96 UDP datagrams on loopback and checks headers. It prefixes each datagram with its two-byte length for finite replay via `rtpstreamdepay` instead of a live UDP source. It selects software decoding and reads bytes rather than opening a window or speaker. Both GStreamer libav and FFmpeg use libavcodec; the RTP depayloading paths differ.

Passed on receiver `1e1457e`, macOS arm64 sender, GStreamer 1.26.2 in an isolated Debian 13 x86-64 container. L16 at 44.1 kHz matched 44,100 stereo pairs after big-endian to little-endian conversion. H.264 and H.265 at 90 kHz each matched all 30 160×96 I420 pictures byte-for-byte against the separately depayloaded FFmpeg output. All 14 export cases including manual checks passed. This tests the clear export API, not native HEVC input, sender volume over RTP, real-time pacing or full UxPlay parity. No UxPlay binary ran this comparison.
