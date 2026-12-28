//! Public consumer: a paired provider sender and a memory-only stereo sink.
use super::*;
use cidermill_airplay::audio::{
    StreamFormat, StreamSetup, StreamSetupResponse, StreamType, rtp::PacketSealer,
};
use openplayd::{
    discovery::native::MUSIC_FEATURES,
    music::{Encoded, Output, Parameter, Pcm, Reply, Sink},
};
use std::net::UdpSocket;

const KEY: [u8; 32] = [51; 32];
const RAMP: &[u8] = include_bytes!("../fixtures/music/ramp.alac");
const SETUP: &str = "SETUP rtsp://x/1";
const RECORD: &str = "RECORD rtsp://x/1";
const STOP: &str = "TEARDOWN rtsp://x/1";
const LIMIT: Duration = Duration::from_secs(2);

#[test]
fn music_cli_requires_explicit_sound_and_a_terminal_before_any_listener() {
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_openplayd"))
            .args(args)
            .output()
            .unwrap()
    };
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(
        String::from_utf8_lossy(&help.stdout).contains("--music --bind IP:PORT --sound [DEVICE]")
    );
    for args in [
        &["--music", "--bind", "127.0.0.1:0"][..],
        &["--music", "--bind", "127.0.0.1:0", "--direct", "--sound"],
        &[
            "--music",
            "--bind",
            "127.0.0.1:0",
            "--sound",
            "--mirror-sync",
            "10",
        ],
        &[
            "--music",
            "--bind",
            "127.0.0.1:0",
            "--sound",
            "--music-sync",
            "1000",
        ],
        &["--music", "--bind", "127.0.0.1:0", "--sound", "--no-video"],
    ] {
        let refusal = run(args);
        assert!(!refusal.status.success() && refusal.stdout.is_empty());
        assert!(String::from_utf8_lossy(&refusal.stderr).contains("usage: openplayd --music"));
    }
    let display = run(&["--music", "--bind", "127.0.0.1:0", "--sound", "--artwork"]);
    assert!(!display.status.success() && display.stdout.is_empty());
    let expected = if cfg!(feature = "artwork") {
        "terminal"
    } else {
        "usage: openplayd --music"
    };
    assert!(String::from_utf8_lossy(&display.stderr).contains(expected));
    // stdout is not a terminal. No PIN, player check or advertising is possible.
    let refusal = run(&[
        "--music",
        "--bind",
        "127.0.0.1:0",
        "--sound",
        "synthetic-canary",
        "--music-sync",
        "-40",
        "--volume",
        "0.5",
    ]);
    assert!(!refusal.status.success() && refusal.stdout.is_empty());
    let error = String::from_utf8_lossy(&refusal.stderr);
    assert!(error.contains("terminal") && !error.contains("synthetic-canary"));
}

#[derive(Debug, PartialEq)]
enum Event {
    Open,
    Samples(u64, u16, u64, Vec<u8>, Duration),
    Reset(u64),
    Closed,
}
struct Memory {
    events: mpsc::Sender<Event>,
    blocked: bool,
    encoded: Option<(u64, u16)>,
}
impl Sink for Memory {
    fn encoded(&mut self, unit: Encoded<'_>) {
        assert_eq!(unit.bytes, RAMP);
        assert_eq!(unit.duration_samples, 352);
        assert_eq!(&unit.cookie[20..], &44100u32.to_be_bytes());
        assert!(
            self.encoded
                .replace((unit.generation, unit.sequence))
                .is_none()
        );
    }
    fn write(&mut self, pcm: Pcm<'_>) -> io::Result<()> {
        assert_eq!(self.encoded.take(), Some((pcm.generation, pcm.sequence)));
        if self.blocked {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.events
            .send(Event::Samples(
                pcm.generation,
                pcm.sequence,
                pcm.lost,
                pcm.samples.to_vec(),
                pcm.playout,
            ))
            .unwrap();
        Ok(())
    }
    fn reset(&mut self, generation: u64) -> io::Result<()> {
        self.events.send(Event::Reset(generation)).unwrap();
        Ok(())
    }
    fn parameter(&mut self, p: Parameter<'_>) -> Reply {
        if p.write
            && p.order == 75
            && p.rtp_info == Some("rtptime=352")
            && p.content_type == Some("application/x-dmap-tagged")
            && p.body == [42; 2048]
        {
            Reply::Applied
        } else {
            Reply::Unsupported
        }
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Closed);
    }
}
struct Rig {
    receiver: Arc<Receiver>,
    pins: mpsc::Receiver<String>,
    events: mpsc::Receiver<Event>,
    udp: UdpSocket,
}
impl Rig {
    fn new(grant: Duration, blocked: bool) -> Self {
        Self::with_output(grant, blocked, |output| output)
    }
    fn with_output(grant: Duration, blocked: bool, wrap: impl FnOnce(Output) -> Output) -> Self {
        let (send, pins) = mpsc::channel();
        let (report, events) = mpsc::channel();
        let receiver = Receiver::with_limits(WAIT * 4, grant, move |pin| {
            send.send(pin.to_owned()).unwrap()
        })
        .with_music(wrap(Output {
            check: Box::new(|| Ok(())),
            open: Box::new(move |_, expires| {
                assert!(expires > Instant::now());
                report.send(Event::Open).unwrap();
                Ok(Box::new(Memory {
                    events: report.clone(),
                    blocked,
                    encoded: None,
                }))
            }),
        }))
        .unwrap();
        Self {
            receiver: Arc::new(receiver),
            pins,
            events,
            udp: UdpSocket::bind("127.0.0.1:0").unwrap(),
        }
    }
    fn paired(&self) -> (Peer, EncryptedTransport) {
        let mut peer = connect(&self.receiver);
        let credentials = peer.pair(&self.pins);
        let mut channel = peer.verify(&credentials);
        assert_eq!(peer.sealed(&mut channel, "OPTIONS *").0, 200);
        assert!(self.events.try_recv().is_err());
        let mut dict = plist::Dictionary::new();
        dict.insert("timingProtocol".into(), "NTP".into());
        dict.insert(
            "timingPort".into(),
            self.udp.local_addr().unwrap().port().into(),
        );
        let mut setup = Vec::new();
        plist::Value::Dictionary(dict)
            .to_writer_binary(&mut setup)
            .unwrap();
        assert_eq!(peer.sealed_body(&mut channel, SETUP, &setup).0, 200);
        (peer, channel)
    }
    fn start(&self) -> (Peer, EncryptedTransport, StreamSetupResponse) {
        let (mut peer, mut channel) = self.paired();
        let (status, body) = peer.sealed_body(&mut channel, SETUP, &stream(StreamType::Realtime));
        assert_eq!(status, 200);
        let ports = StreamSetupResponse::parse(&body).unwrap();
        assert_eq!(ports.stream_type, Some(96));
        assert_ne!(ports.control_port, 0);
        assert_eq!(self.events.recv_timeout(WAIT).unwrap(), Event::Open);
        assert_eq!(peer.sealed(&mut channel, RECORD).0, 200);
        (peer, channel, ports)
    }
    fn send(&self, port: u16, packet: &[u8]) {
        self.udp.send_to(packet, ("127.0.0.1", port)).unwrap();
    }
    fn expect(&self, generation: u64, sequence: u16, lost: u64) {
        self.expect_gain(generation, sequence, lost, 1.0);
    }
    fn expect_gain(&self, generation: u64, sequence: u16, lost: u64, scale: f64) -> Duration {
        let expected: Vec<_> = (0..352_i32)
            .flat_map(|i| [151 * i - 30000, 31000 - 173 * i])
            .flat_map(|s| ((f64::from(s) * scale).round() as i16).to_le_bytes())
            .collect();
        let Event::Samples(g, seq, gaps, pcm, deadline) = self.events.recv_timeout(WAIT).unwrap()
        else {
            panic!("expected decoded music");
        };
        assert_eq!((g, seq, gaps), (generation, sequence, lost));
        assert_eq!(pcm, expected);
        deadline
    }
    fn closed(&self, ports: StreamSetupResponse) {
        assert_eq!(self.events.recv_timeout(LIMIT).unwrap(), Event::Closed);
        for port in [ports.data_port, ports.control_port] {
            UdpSocket::bind(("127.0.0.1", port)).unwrap();
        }
    }
}
fn stream(kind: StreamType) -> Vec<u8> {
    StreamSetup::new(kind, StreamFormat::ALAC_44100_16_STEREO, 1234, KEY, 123)
        .body()
        .unwrap()
}
fn packet(sealer: &mut PacketSealer, seq: u16, time: u32) -> Vec<u8> {
    let mut header = [0; 12];
    header[..2].copy_from_slice(&[0x80, 96]);
    header[2..4].copy_from_slice(&seq.to_be_bytes());
    header[4..8].copy_from_slice(&time.to_be_bytes());
    sealer.seal(&header, RAMP).unwrap()
}

#[test]
fn music_preflight_and_resume_without_flush() {
    let rig = Rig::new(WAIT * 6, false);
    let (mut peer, mut channel, ports) = rig.start();
    assert_eq!(peer.sealed(&mut channel, "PAUSE rtsp://x/1").0, 200);
    let mut sealer = PacketSealer::new(&KEY);
    rig.send(ports.data_port, &packet(&mut sealer, 20, 0));
    rig.send(ports.data_port, &packet(&mut sealer, 21, 352));
    assert!(rig.events.recv_timeout(Duration::from_millis(120)).is_err());
    assert_eq!(peer.sealed(&mut channel, RECORD).0, 200);
    rig.expect(0, 20, 0);
    rig.expect(0, 21, 0);
    assert_eq!(peer.sealed(&mut channel, STOP).0, 200);
    rig.closed(ports);
    assert_eq!(peer.sealed(&mut channel, "OPTIONS *").0, 200);
    peer.finish().unwrap();
}

#[test]
fn music_volume_is_applied_after_the_encoded_tap_and_reset_for_the_next_owner() {
    use openplayd::output::{
        gain::Settings,
        routing::{Routing, Sync as MusicSync},
    };
    const GET: &str = "GET_PARAMETER rtsp://x/1";
    const SET: &str = "SET_PARAMETER rtsp://x/1";
    let mut rig = Rig::new(WAIT * 6, false);
    let Ok(receiver) = Arc::try_unwrap(rig.receiver) else {
        panic!("unexpected receiver clone");
    };
    let mut routing = Routing::default();
    routing.music = MusicSync::offset(40).unwrap();
    rig.receiver = Arc::new(
        receiver
            .with_gain(Settings::new(-12.0, -6.0).unwrap())
            .with_routing(routing),
    );
    let (mut peer, mut channel, ports) = rig.start();
    let mut sealer = PacketSealer::new(&KEY);
    rig.send(ports.data_port, &packet(&mut sealer, 0, 0));
    let first = rig.expect_gain(0, 0, 0, 10f64.powf(-12.0 / 20.0));
    assert!(first >= Duration::from_millis(100));
    let raise = b"SET_PARAMETER rtsp://x/1 RTSP/1.0\r\nCSeq: 75\r\nContent-Type: text/parameters\r\nContent-Length: 11\r\n\r\nvolume: 0\r\n";
    assert_eq!(peer.send_sealed(&mut channel, raise).0, 200);
    assert_eq!(peer.sealed_body(&mut channel, SET, b"volume: NaN").0, 400);
    assert_eq!(
        peer.sealed_body(&mut channel, GET, b"volume\r\n"),
        (200, b"volume: -6.0\r\n".to_vec())
    );
    rig.send(ports.data_port, &packet(&mut sealer, 1, 352));
    assert_eq!(
        rig.expect_gain(0, 1, 0, 10f64.powf(-6.0 / 20.0)),
        first + Duration::from_nanos(7_981_859)
    );
    assert_eq!(peer.sealed_body(&mut channel, SET, b"volume: -144").0, 200);
    let flush = b"FLUSH rtsp://x/1 RTSP/1.0\r\nCSeq: 77\r\nRTP-Info: seq=2;rtptime=704\r\n\r\n";
    assert_eq!(peer.send_sealed(&mut channel, flush).0, 200);
    assert_eq!(rig.events.recv_timeout(WAIT).unwrap(), Event::Reset(1));
    rig.send(ports.data_port, &packet(&mut sealer, 2, 704));
    rig.expect_gain(1, 2, 0, 0.0);
    assert_eq!(peer.sealed(&mut channel, STOP).0, 200);
    peer.finish().unwrap();
    rig.closed(ports);
    let (mut next, mut channel, ports) = rig.start();
    assert_eq!(
        next.sealed_body(&mut channel, GET, b"volume"),
        (200, b"volume: -12.0\r\n".to_vec())
    );
    next.finish().unwrap();
    rig.closed(ports);
}

#[test]
fn paired_audio_only_reorders_pauses_flushes_and_releases() {
    let rig = Rig::new(WAIT * 6, false);
    let (mut peer, mut channel, ports) = rig.start();
    let mut sealer = PacketSealer::new(&KEY);
    let first = packet(&mut sealer, 65534, 0);
    let second = packet(&mut sealer, 65535, 352);
    let third = packet(&mut sealer, 0, 704);
    rig.send(ports.data_port, &[0; 2049]);
    rig.send(
        ports.data_port,
        &packet(&mut PacketSealer::new(&[90; 32]), 6, 0),
    );
    for p in [&first, &third, &third, &second] {
        rig.send(ports.data_port, p);
    }
    for seq in [65534, 65535, 0] {
        rig.expect(0, seq, 0);
    }
    let mut metadata = b"SET_PARAMETER rtsp://x/1 RTSP/1.0\r\nCSeq: 75\r\nRTP-Info: rtptime=352\r\nContent-Type: application/x-dmap-tagged\r\nContent-Length: 2048\r\n\r\n".to_vec();
    metadata.extend([42; 2048]);
    assert_eq!(peer.send_sealed(&mut channel, &metadata).0, 200);
    assert_eq!(
        peer.sealed_body(&mut channel, "GET_PARAMETER rtsp://x/1", b"volume"),
        (200, b"volume: 0.0\r\n".to_vec())
    );
    assert_eq!(peer.sealed(&mut channel, "PAUSE rtsp://x/1").0, 200);
    rig.send(ports.data_port, &packet(&mut sealer, 1, 1056));
    assert!(rig.events.recv_timeout(Duration::from_millis(120)).is_err());
    let flush =
        b"FLUSH rtsp://x/1 RTSP/1.0\r\nCSeq: 77\r\nRTP-Info: seq=65534;rtptime=8000\r\n\r\n";
    assert_eq!(peer.send_sealed(&mut channel, flush).0, 200);
    assert_eq!(rig.events.recv_timeout(WAIT).unwrap(), Event::Reset(1));
    rig.send(ports.data_port, &packet(&mut sealer, 2, 1408));
    assert_eq!(peer.sealed(&mut channel, RECORD).0, 200);
    rig.send(ports.data_port, &packet(&mut sealer, 65534, 8000));
    rig.send(ports.data_port, &packet(&mut sealer, 0, 8704));
    rig.expect(1, 65534, 1);
    rig.expect(1, 0, 1);
    rig.send(ports.data_port, &packet(&mut sealer, 65535, 8352));
    let start = Instant::now();
    assert_eq!(peer.sealed(&mut channel, STOP).0, 200);
    peer.finish().unwrap();
    rig.closed(ports);
    assert!(start.elapsed() < LIMIT);
    let (next, _, ports) = rig.start();
    next.finish().unwrap();
    rig.closed(ports);
}

#[cfg(feature = "artwork")]
#[test]
fn music_artwork_owner_updates_and_flush_clears_without_a_terminal() {
    use openplayd::output::now_playing::{Cover, Metadata, Sink as Display};
    struct Screen(mpsc::Sender<bool>);
    impl Display for Screen {
        fn present(&mut self, metadata: &Metadata, _: Option<&Cover>) {
            assert_eq!(metadata.title.as_deref(), Some("demo"));
            self.0.send(true).unwrap();
        }
        fn clear(&mut self) {
            let _ = self.0.send(false);
        }
    }
    let (show, display) = mpsc::channel();
    let rig = Rig::with_output(WAIT * 6, false, |output| {
        output.with_artwork(move || Ok(Screen(show.clone())))
    });
    let (mut peer, mut channel, ports) = rig.start();
    let meta=b"SET_PARAMETER rtsp://x/1 RTSP/1.0\r\nCSeq: 75\r\nRTP-Info: rtptime=352\r\nContent-Type: application/x-dmap-tagged\r\nContent-Length: 20\r\n\r\nmlit\0\0\0\x0cminm\0\0\0\x04demo";
    assert_eq!(peer.send_sealed(&mut channel, meta).0, 200);
    assert!(display.recv_timeout(WAIT).unwrap());
    assert_eq!(peer.send_sealed(&mut channel, meta).0, 400);
    let flush = b"FLUSH rtsp://x/1 RTSP/1.0\r\nCSeq: 77\r\nRTP-Info: seq=0;rtptime=352\r\n\r\n";
    assert_eq!(peer.send_sealed(&mut channel, flush).0, 200);
    assert!(!display.recv_timeout(WAIT).unwrap());
    assert_eq!(rig.events.recv_timeout(WAIT).unwrap(), Event::Reset(1));
    rig.send(
        ports.data_port,
        &packet(&mut PacketSealer::new(&KEY), 0, 352),
    );
    rig.expect(1, 0, 0);
    peer.finish().unwrap();
    rig.closed(ports);
}

#[test]
fn no_output_before_grant_and_supported_setup() {
    assert!(
        Receiver::new(|_| {})
            .with_music(Output {
                check: Box::new(|| Err(io::ErrorKind::NotFound.into())),
                open: Box::new(|_, _| panic!("must not open")),
            })
            .is_err()
    );
    let rig = Rig::new(WAIT * 5, false);
    let mut peer = connect(&rig.receiver);
    let info: plist::Dictionary = plist::from_bytes(&peer.request("GET /info", &[]).1).unwrap();
    assert!(!info.contains_key("displays"));
    assert_eq!(
        info["features"].as_unsigned_integer(),
        Some(FEATURES | MUSIC_FEATURES)
    );
    assert_eq!(peer.request(SETUP, &stream(StreamType::Realtime)).0, 470);
    assert!(peer.finish().is_err());
    let (mut peer, mut channel) = rig.paired();
    assert_eq!(
        peer.sealed_body(&mut channel, SETUP, &stream(StreamType::Buffered))
            .0,
        501
    );
    assert!(peer.finish().is_err());
    assert!(rig.events.try_recv().is_err());
}

#[test]
fn blocked_sink_and_expired_grant_stop_the_route() {
    for blocked in [true, false] {
        let rig = Rig::new(
            if blocked {
                WAIT * 5
            } else {
                Duration::from_secs(1)
            },
            blocked,
        );
        let (peer, _, ports) = rig.start();
        let start = Instant::now();
        if blocked {
            rig.send(ports.data_port, &packet(&mut PacketSealer::new(&KEY), 0, 0));
        }
        rig.closed(ports);
        assert!(peer.finish().is_err());
        assert!(start.elapsed() < LIMIT);
    }
}

#[test]
fn music_ownership_hold_and_takeover() {
    use openplayd::session::ownership::Ownership;
    for policy in [Ownership::Hold, Ownership::Takeover] {
        let mut rig = Rig::new(WAIT * 6, false);
        let Ok(receiver) = Arc::try_unwrap(rig.receiver) else {
            panic!("unexpected receiver clone");
        };
        rig.receiver = Arc::new(receiver.with_ownership(policy));
        let (first, _, _) = rig.start();
        let (mut second, mut channel) = rig.paired();
        let (status, _) = second.sealed_body(&mut channel, SETUP, &stream(StreamType::Realtime));
        if policy == Ownership::Hold {
            assert_eq!(status, 503);
            assert!(second.finish().is_err());
            assert!(rig.events.try_recv().is_err());
            first.finish().unwrap();
        } else {
            assert_eq!(status, 200);
            let _ = first.finish();
            assert_eq!(rig.events.recv_timeout(WAIT).unwrap(), Event::Closed);
            assert_eq!(rig.events.recv_timeout(WAIT).unwrap(), Event::Open);
            second.finish().unwrap();
        }
        assert_eq!(rig.events.recv_timeout(WAIT).unwrap(), Event::Closed);
    }
}

#[cfg(all(unix, feature = "artwork"))]
#[test]
fn music_export_writes_only_for_the_active_track_and_cleans_up_on_stop() {
    use openplayd::export::{Exports, Options, Presentation, Source};
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, PermissionsExt},
    };
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("openplayd-music-snapshot-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let path = dir.join("track");
    let plan = Exports::new(
        &dir,
        Options {
            metadata: Some("track".to_owned()),
            ..Default::default()
        },
        |err| panic!("export failed: {err:?}"),
    )
    .unwrap();
    let tracks = plan.track_files().unwrap();
    let rig = Rig::with_output(WAIT * 6, false, |output| {
        plan.music(output.with_artwork(move || {
            Ok(Presentation {
                terminal: None,
                writer: Some(tracks.writer(Source::OwnedAudio(0)).unwrap()),
            })
        }))
    });
    assert!(!path.exists());
    let (mut peer, mut channel, ports) = rig.start();
    let meta=b"SET_PARAMETER rtsp://x/1 RTSP/1.0\r\nCSeq: 75\r\nRTP-Info: rtptime=352\r\nContent-Type: application/x-dmap-tagged\r\nContent-Length: 20\r\n\r\nmlit\0\0\0\x0cminm\0\0\0\x04demo";
    assert_eq!(peer.send_sealed(&mut channel, meta).0, 200);
    let deadline = Instant::now() + WAIT;
    while !path.exists() {
        assert!(Instant::now() < deadline, "missing current track");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), "Title: demo\n");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(peer.sealed(&mut channel, STOP).0, 200);
    rig.closed(ports);
    assert!(!path.exists());
    fs::remove_dir(dir).unwrap();
}
