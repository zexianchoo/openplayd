use super::*;
use std::{net::UdpSocket, time::Duration};
fn pair(pt: u8, bytes: u32) -> (UdpSocket, Forwarder) {
    let listener = UdpSocket::bind("127.0.0.1:0").unwrap();
    listener
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let route = Forwarder::new(
        Source::OwnedMirror(2),
        listener.local_addr().unwrap(),
        pt,
        bytes,
    )
    .unwrap();
    (listener, route)
}
#[derive(Default)]
struct Packets {
    seq: u16,
    stream: Vec<u8>,
}
impl Packets {
    fn receive(&mut self, sock: &UdpSocket, time: u32, pt: u8) -> (bool, Vec<u8>) {
        let mut data = [0; 1500];
        let size = sock.recv(&mut data).unwrap();
        assert!((12..=1200).contains(&size));
        self.stream.extend((size as u16).to_be_bytes());
        self.stream.extend(&data[..size]);
        assert_eq!(data[0], 128);
        assert_eq!(data[1] & 127, pt);
        assert_eq!(data[2..4], self.seq.to_be_bytes());
        self.seq = self.seq.wrapping_add(1);
        assert_eq!(data[4..8], time.to_be_bytes());
        (data[1] & 128 != 0, data[12..size].to_vec())
    }
}
#[test]
fn one_second_l16_on_only_selected_socket() {
    collect_l16();
}
fn collect_l16() -> (Packets, Vec<u8>) {
    let mut pcm = Vec::new();
    let (listener, mut audio) = pair(96, 200000);
    let observer = UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut packets = Packets::default();
    for i in 0..100u32 {
        let mut block = vec![];
        let mut expected = vec![];
        for frame in i * 441..(i + 1) * 441 {
            let n = frame as u16;
            for value in [n, !n] {
                block.extend(value.to_le_bytes());
                expected.extend(value.to_be_bytes())
            }
        }
        audio.pcm(2, i * 441, &block).unwrap();
        pcm.extend(block);
        let mut received = vec![];
        while received.len() < expected.len() {
            let (_, data) = packets.receive(&listener, i * 441 + received.len() as u32 / 4, 96);
            assert!(!data.is_empty() && data.len().is_multiple_of(4));
            received.extend(data)
        }
        assert_eq!(received, expected)
    }
    drop(audio);
    observer.set_nonblocking(true).unwrap();
    assert!(observer.recv(&mut [0; 1]).is_err());
    assert!(listener.recv(&mut [0; 1]).is_err());
    (packets, pcm)
}
#[test]
fn both_fragmentation_formats_and_failed_audio_route() {
    for hevc in [false, true] {
        let (listener, mut video) = pair(104, 200000);
        let (_other, mut audio) = pair(100, 16 * 15);
        let mut packets = Packets::default();
        for i in 0..30 {
            let result = audio.pcm(2, i, &[0; 4]);
            assert_eq!(result.is_ok(), i < 15);
            let mut unit = if hevc { vec![38, 1] } else { vec![0x65] };
            unit.extend(vec![i as u8; 3000]);
            video
                .nal(
                    2,
                    if hevc { Codec::H265 } else { Codec::H264 },
                    3000 * i,
                    true,
                    &unit,
                )
                .unwrap();
            let mut decoded = vec![];
            loop {
                let (last, data) = packets.receive(&listener, 3000 * i, 104);
                let header = if hevc {
                    assert_eq!(data[..2], [98, 1]);
                    2
                } else {
                    assert_eq!(data[0], 0x7c);
                    1
                };
                let fu = data[header];
                assert_eq!(fu & 128 != 0, decoded.is_empty());
                assert_eq!(fu & 64 != 0, last);
                if decoded.is_empty() {
                    if hevc {
                        decoded.extend([(fu & 63) << 1, data[1]])
                    } else {
                        decoded.push(0x60 | fu & 31)
                    }
                }
                decoded.extend(&data[header + 1..]);
                if last {
                    break;
                }
            }
            assert_eq!(decoded, unit)
        }
    }
}
/// Independent depayloader, including the header bits preserved in FU packets.
fn depayload(
    sock: &UdpSocket,
    packets: &mut Packets,
    time: u32,
    pt: u8,
    hevc: bool,
) -> (bool, Vec<u8>, bool) {
    let mut out = vec![];
    loop {
        let (marker, data) = packets.receive(sock, time, pt);
        let index = if hevc && data[0] >> 1 & 63 == 49 {
            2
        } else if !hevc && data[0] & 31 == 28 {
            1
        } else {
            return (marker, data, false);
        };
        let fu = data[index];
        assert_eq!(fu & 128 != 0, out.is_empty());
        if out.is_empty() {
            if hevc {
                out.extend([data[0] & 129 | (fu & 63) << 1, data[1]])
            } else {
                out.push(data[0] & 224 | fu & 31)
            }
        }
        out.extend(&data[index + 1..]);
        if fu & 64 != 0 {
            return (marker, out, true);
        }
        assert!(!marker)
    }
}

#[test]
#[ignore = "manual: FFmpeg with libx264 and libx265"]
fn decode_collected_pictures_in_both_formats() {
    check_pictures(false);
}
fn check_pictures(gst: bool) {
    use std::process::Command;
    for hevc in [false, true] {
        let (codec, encoder, format, params, settings) = if hevc {
            (
                Codec::H265,
                "libx265",
                "hevc",
                "-x265-params",
                "aud=1:repeat-headers=1:pools=none:frame-threads=1:log-level=error",
            )
        } else {
            (
                Codec::H264,
                "libx264",
                "h264",
                "-x264-params",
                "aud=1:repeat-headers=1",
            )
        };
        let source = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x96:rate=30:duration=1",
                "-c:v",
                encoder,
                "-threads",
                "1",
                "-bf",
                "0",
                params,
                settings,
                "-f",
                format,
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(source.status.success());
        let mut starts = source
            .stdout
            .windows(3)
            .enumerate()
            .filter(|(_, w)| *w == [0, 0, 1])
            .map(|(i, _)| i)
            .peekable();
        let mut nals = Vec::new();
        while let Some(i) = starts.next() {
            let mut end = *starts.peek().unwrap_or(&source.stdout.len());
            if starts.peek().is_some() && source.stdout[end - 1] == 0 {
                end -= 1
            }
            nals.push(&source.stdout[i + 3..end])
        }
        let aud = |n: &&[u8]| {
            if hevc {
                n[0] >> 1 & 63 == 35
            } else {
                n[0] & 31 == 9
            }
        };
        let pt = if gst { 96 } else { 102 };
        let (sock, mut forward) = pair(pt, 2 * 1024 * 1024);
        let mut packets = Packets::default();
        let mut pictures = 0;
        let mut fragments = 0;
        let mut output = vec![];
        for (i, nal) in nals.iter().enumerate() {
            let last = nals.get(i + 1).is_none_or(aud);
            let time = pictures * 3000;
            forward.nal(2, codec, time, last, nal).unwrap();
            let (marked, raw, fragmented) = depayload(&sock, &mut packets, time, pt, hevc);
            assert_eq!(marked, last);
            assert_eq!(raw, *nal);
            output.extend([0, 0, 0, 1]);
            output.extend(raw);
            pictures += u32::from(marked);
            fragments += u32::from(fragmented)
        }
        assert_eq!(pictures, 30);
        assert!(fragments > 0);
        let dir = Files::new();
        fs::write(dir.0.join("collected"), output).unwrap();
        let result = Command::new("ffmpeg")
            .current_dir(&dir.0)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-threads",
                "1",
                "-f",
                format,
                "-i",
                "collected",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(result.status.success() && result.stderr.is_empty());
        assert_eq!(result.stdout.len(), 30 * 160 * 96 * 3 / 2);
        if gst {
            let codec = if hevc { "265" } else { "264" };
            gst_decode(
                &packets.stream,
                &format!(
                    "application/x-rtp-stream,media=video,clock-rate=90000,encoding-name=H{codec},payload=96 ! rtpstreamdepay ! rtph{codec}depay ! h{codec}parse ! avdec_h{codec} ! videoconvert ! video/x-raw,format=I420"
                ),
                &result.stdout,
            );
        }
    }
}
// UxPlay v1.73.7 README.txt, -artp and -vrtp (see M14 evidence).
// Replay the UDP datagrams with RFC 4571 framing so the receiver sees a
// deterministic EOF. Never open the example's actual speaker or window.
fn gst_decode(capture: &[u8], pipeline: &str, expected: &[u8]) {
    let files = Files::new();
    let input = files.0.join("stream.rtp");
    fs::write(&input, capture).unwrap();
    let result = std::process::Command::new("gst-launch-1.0")
        .args(["-q", "fdsrc", "fd=0", "!"])
        .args(pipeline.split_whitespace())
        .args(["!", "fdsink", "fd=1", "sync=false"])
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout.len(), expected.len(), "{pipeline}");
    let mismatch = result.stdout.iter().zip(expected).position(|(a, b)| a != b);
    assert_eq!(mismatch, None, "first mismatched byte: {pipeline}");
}

#[test]
#[ignore = "manual: GStreamer RTP, parsers, libav and FFmpeg with libx264/libx265"]
fn uxplay_receiver_recipes() {
    let (capture, pcm) = collect_l16();
    gst_decode(
        &capture.stream,
        "application/x-rtp-stream,media=audio,payload=96,clock-rate=44100,encoding-name=L16,format=S16BE,channels=2 ! rtpstreamdepay ! rtpL16depay ! audioconvert ! audio/x-raw,format=S16LE,channels=2,rate=44100",
        &pcm,
    );
    check_pictures(true);
}

#[test]
fn refuse_nonlocal_invalid_or_unowned() {
    for addr in [
        "192.0.2.1:9000",
        "0.0.0.0:9000",
        "127.0.0.1:0",
        "[ff02::1]:9000",
    ] {
        assert!(Forwarder::new(AUDIO, addr.parse().unwrap(), 96, 100).is_err())
    }
    assert!(
        Forwarder::new(
            Source::Unauthorized,
            "127.0.0.1:9".parse().unwrap(),
            96,
            100
        )
        .is_err()
    );
    let (_sock, mut route) = pair(96, 4096);
    assert_eq!(route.pcm(1, 0, &[0; 4]), Err(Error::Stale))
}
