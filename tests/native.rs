//! Native admission over loopback TCP. The peer is the provider crate's own
//! sender, so this shows self-consistency, not Apple interoperability.
use cidermill_airplay::{
    OsRng, Tlv8,
    cipher::EncryptedTransport,
    pairing::{HapCredentials, PairSetup, PairSetupStep, PairVerify},
    pairing::{SessionKeys, SetupMode, SetupSecrets, Step},
    tlv8::tag,
};
use openplayd::{discovery::native::FEATURES, native::Receiver};
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(5);

struct Peer {
    socket: TcpStream,
    server: JoinHandle<io::Result<()>>,
    seq: u32,
}

fn receiver() -> (Arc<Receiver>, mpsc::Receiver<String>) {
    let (show, pins) = mpsc::channel();
    let receiver = Receiver::new(move |pin| show.send(pin.to_owned()).unwrap());
    (Arc::new(receiver), pins)
}

fn connect(receiver: &Arc<Receiver>) -> Peer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    socket.set_read_timeout(Some(WAIT)).unwrap();
    let accepted = listener.accept().unwrap().0;
    let receiver = receiver.clone();
    let server = thread::spawn(move || receiver.serve(accepted));
    Peer {
        socket,
        server,
        seq: 0,
    }
}

fn encode(line: &str, seq: u32, body: &[u8]) -> Vec<u8> {
    let mut out = format!("{line} RTSP/1.0\r\nCSeq: {seq}\r\n");
    if !body.is_empty() {
        out += &format!(
            "Content-Type: application/octet-stream\r\nContent-Length: {}\r\n",
            body.len()
        );
    }
    let mut out = (out + "\r\n").into_bytes();
    out.extend_from_slice(body);
    out
}

/// Splits one complete reply into its status code and body.
fn split(bytes: &[u8]) -> Option<(u16, Vec<u8>)> {
    let end = bytes.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = std::str::from_utf8(&bytes[..end]).unwrap();
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .unwrap()
        .parse()
        .unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (bytes.len() >= end + length).then(|| (status, bytes[end..end + length].to_vec()))
}

impl Peer {
    fn request(&mut self, line: &str, body: &[u8]) -> (u16, Vec<u8>) {
        self.seq += 1;
        self.socket
            .write_all(&encode(line, self.seq, body))
            .unwrap();
        let (mut bytes, mut chunk) = (Vec::new(), [0; 1024]);
        loop {
            let count = self.socket.read(&mut chunk).unwrap();
            assert_ne!(count, 0, "closed before a reply");
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(reply) = split(&bytes) {
                return reply;
            }
        }
    }

    fn sealed(&mut self, channel: &mut EncryptedTransport, line: &str) -> (u16, Vec<u8>) {
        self.sealed_body(channel, line, &[])
    }

    fn sealed_body(
        &mut self,
        channel: &mut EncryptedTransport,
        line: &str,
        body: &[u8],
    ) -> (u16, Vec<u8>) {
        self.seq += 1;
        self.send_sealed(channel, &encode(line, self.seq, body))
    }

    fn send_sealed(&mut self, channel: &mut EncryptedTransport, bytes: &[u8]) -> (u16, Vec<u8>) {
        let request = channel.seal(bytes).unwrap();
        self.socket.write_all(&request).unwrap();
        let (mut plain, mut chunk) = (Vec::new(), [0; 1024]);
        loop {
            let count = self.socket.read(&mut chunk).unwrap();
            assert_ne!(count, 0, "closed before a reply");
            channel.push(&chunk[..count]);
            while let Some(frame) = channel.open_next().unwrap() {
                plain.extend_from_slice(&frame);
            }
            if let Some(reply) = split(&plain) {
                return reply;
            }
        }
    }

    fn exchange(&mut self, line: &str, body: &[u8]) -> Tlv8 {
        let (status, body) = self.request(line, body);
        assert_eq!(status, 200);
        Tlv8::decode(&body).unwrap()
    }

    fn pair(&mut self, pins: &mpsc::Receiver<String>) -> HapCredentials {
        assert_eq!(self.request("POST /pair-pin-start", &[]).0, 200);
        let mut sender = PairSetup::new(SetupMode::Pin, &mut OsRng);
        sender.set_pin(pins.recv_timeout(WAIT).unwrap());
        let mut body = sender.start().unwrap().encode();
        loop {
            let reply = self.exchange("POST /pair-setup", &body);
            match sender.handle(&reply).unwrap() {
                PairSetupStep::Send(next) => body = next.encode(),
                PairSetupStep::Done(SetupSecrets::Paired(credentials)) => return credentials,
                step => panic!("unexpected {step:?}"),
            }
        }
    }

    fn verify(&mut self, credentials: &HapCredentials) -> EncryptedTransport {
        EncryptedTransport::new(&self.verify_keys(credentials))
    }

    fn verify_keys(&mut self, credentials: &HapCredentials) -> SessionKeys {
        let mut sender = PairVerify::with_credentials(credentials, &mut OsRng).unwrap();
        let m2 = self.exchange("POST /pair-verify", &sender.start().unwrap().encode());
        let Step::Send(m3) = sender.handle(&m2).unwrap() else {
            panic!("the sender must still prove itself");
        };
        let m4 = self.exchange("POST /pair-verify", &m3.encode());
        let Step::Done(keys) = sender.handle(&m4).unwrap() else {
            panic!("pair-verify must finish");
        };
        keys
    }

    fn finish(self) -> io::Result<()> {
        drop(self.socket);
        self.server.join().unwrap()
    }
}

fn prompt_receiver(
    timeout: Duration,
) -> (
    Arc<Receiver>,
    mpsc::Receiver<String>,
    mpsc::Receiver<openplayd::native::PinEvent>,
) {
    let (show, pins) = mpsc::channel();
    let (emit, events) = mpsc::channel();
    let receiver =
        Receiver::with_limits(timeout, WAIT, move |pin| show.send(pin.to_owned()).unwrap())
            .with_pin_events(move |event| emit.send(event).unwrap());
    (Arc::new(receiver), pins, events)
}

#[test]
fn pin_events_end_on_setup_without_waiting_for_verify_or_playback() {
    use openplayd::native::PinEvent::{Ended, Shown};
    let (receiver, pins, events) = prompt_receiver(WAIT * 4);
    let mut peer = connect(&receiver);
    assert_eq!(peer.request("GET /info", &[]).0, 200);
    assert!(events.try_recv().is_err());
    let credentials = peer.pair(&pins);
    assert_eq!(events.recv_timeout(WAIT).unwrap(), Shown);
    assert_eq!(events.recv_timeout(WAIT).unwrap(), Ended);
    let mut channel = peer.verify(&credentials);
    assert_eq!(peer.sealed(&mut channel, "GET /info").0, 200);
    peer.finish().unwrap();
    assert!(events.try_recv().is_err());
}

#[test]
fn pin_events_balance_on_repeat_disconnect_refusal_and_timeout() {
    use openplayd::native::PinEvent::{Ended, Shown};
    for cause in ["disconnect", "malformed", "timeout"] {
        let limit = if cause == "timeout" {
            Duration::from_secs(1)
        } else {
            WAIT * 4
        };
        let (receiver, _pins, events) = prompt_receiver(limit);
        let mut peer = connect(&receiver);
        for _ in 0..2 {
            assert_eq!(peer.request("POST /pair-pin-start", &[]).0, 200);
        }
        assert_eq!(events.recv_timeout(WAIT).unwrap(), Shown);
        assert!(events.try_recv().is_err());
        match cause {
            "disconnect" => peer.finish().unwrap(),
            "malformed" => {
                assert_eq!(peer.request("POST /pair-setup", &[1]).0, 400);
                assert!(peer.finish().is_err());
            }
            _ => {
                assert_eq!(peer.socket.read(&mut [0]).unwrap(), 0);
                assert!(peer.finish().is_err());
            }
        }
        assert_eq!(events.recv_timeout(WAIT).unwrap(), Ended);
        assert!(events.try_recv().is_err());
    }
}

#[test]
fn native_name_bounds_and_info() {
    for name in ["", " ", " x", "x ", "x\ny", "-x", &"é".repeat(32)] {
        assert!(Receiver::new(|_| {}).with_name(name).is_err());
    }
    let name = format!("{} TV", "é".repeat(30));
    let receiver = Arc::new(Receiver::new(|_| {}).with_name(&name).unwrap());
    assert_eq!(receiver.identity().unwrap().name(), name);
    let mut peer = connect(&receiver);
    let info: plist::Dictionary = plist::from_bytes(&peer.request("GET /info", &[]).1).unwrap();
    assert_eq!(info["name"].as_string(), Some(name.as_str()));
    assert_eq!(info["model"].as_string(), Some("openplayd"));
    peer.finish().unwrap();
}

#[test]
fn pairs_encrypts_and_refuses_unimplemented_routes() {
    let (receiver, pins) = receiver();
    let mut peer = connect(&receiver);
    let (status, plain_info) = peer.request("GET /info", &[]);
    assert_eq!(status, 200);
    let info: plist::Dictionary = plist::from_bytes(&plain_info).unwrap();
    assert_eq!(
        info["features"].as_unsigned_integer(),
        Some(FEATURES),
        "the connection and the advertisement must agree"
    );
    assert_eq!(info["name"].as_string(), Some("openplayd"));
    assert_eq!(info["statusFlags"].as_unsigned_integer(), Some(0x208));
    assert!(!info.contains_key("displays"));

    let credentials = peer.pair(&pins);
    let mut channel = peer.verify(&credentials);
    assert_eq!(
        peer.sealed(&mut channel, "GET /info"),
        (200, plain_info),
        "the same description over the encrypted channel"
    );
    assert_eq!(peer.sealed(&mut channel, "SETUP rtsp://x/1").0, 501);
    assert_eq!(peer.socket.read(&mut [0]).unwrap(), 0);
    let error = peer.finish().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}

#[test]
fn authorized_disconnect_is_clean_and_reconnect_needs_a_new_pin() {
    let (receiver, pins) = receiver();
    let mut first = connect(&receiver);
    let credentials = first.pair(&pins);
    first.verify(&credentials);
    first.finish().unwrap();

    let mut second = connect(&receiver);
    let mut sender = PairVerify::with_credentials(&credentials, &mut OsRng).unwrap();
    let m2 = second.exchange("POST /pair-verify", &sender.start().unwrap().encode());
    let Step::Send(m3) = sender.handle(&m2).unwrap() else {
        panic!("the sender must still prove itself");
    };
    let refusal = second.exchange("POST /pair-verify", &m3.encode());
    assert!(refusal.get_byte(tag::ERROR).is_some());
    // Still unauthorized, but the sender may pair again without reconnecting.
    let credentials = second.pair(&pins);
    let mut channel = second.verify(&credentials);
    assert_eq!(second.sealed(&mut channel, "GET /info").0, 200);
    second.finish().unwrap();
}

#[test]
fn options_before_pairing_keeps_the_connection_open() {
    let (receiver, _pins) = receiver();
    let mut peer = connect(&receiver);
    assert_eq!(peer.request("OPTIONS *", &[]).0, 200);
    assert_eq!(peer.request("GET /info", &[]).0, 200);
}

#[test]
fn plaintext_after_pairing_closes_without_a_reply() {
    let (receiver, pins) = receiver();
    let mut peer = connect(&receiver);
    let credentials = peer.pair(&pins);
    peer.verify(&credentials);
    // Read as a frame, "GE" claims 17735 bytes. Send enough to fill it.
    let forged = [
        b"GET /info RTSP/1.0\r\nCSeq: 9\r\n\r\n".as_slice(),
        &[0; 17800],
    ]
    .concat();
    let _ = peer.socket.write_all(&forged);
    assert!(!matches!(peer.socket.read(&mut [0]), Ok(1..)));
    assert!(peer.finish().is_err());
}

#[test]
fn session_routes_and_predictable_keys_are_refused_before_pairing() {
    let (receiver, _pins) = receiver();
    let mut peer = connect(&receiver);
    assert_eq!(peer.request("SETUP rtsp://x/1", &[]).0, 470);
    assert!(peer.finish().is_err());

    for key in [[0; 32], {
        let mut one = [0; 32];
        one[0] = 1;
        one
    }] {
        let mut m1 = Tlv8::new();
        m1.push_byte(tag::STATE, 1);
        m1.push(tag::PUBLIC_KEY, key.to_vec());
        let mut peer = connect(&receiver);
        assert_eq!(peer.request("POST /pair-verify", &m1.encode()).0, 400);
        assert!(peer.finish().is_err());
    }
}

#[test]
fn pipelined_requests_cannot_outlive_the_pairing_deadline() {
    let limit = Duration::from_secs(1);
    let receiver = Arc::new(Receiver::with_limits(limit, WAIT, |_| {}));
    let peer = connect(&receiver);
    let start = Instant::now();
    let mut socket = peer.socket.try_clone().unwrap();
    // Every write finishes one request and starts the next, so none is idle.
    let request = encode("GET /info", 1, &[]);
    let _ = socket.write_all(&request[..1]);
    let next = [&request[1..], &request[..1]].concat();
    while !peer.server.is_finished() && start.elapsed() < limit * 4 {
        let _ = socket.write_all(&next);
        thread::sleep(Duration::from_millis(20));
    }
    assert!(peer.server.is_finished(), "still open after the deadline");
    assert!(peer.finish().is_err());
}

#[test]
fn grant_expiry_closes_a_connection_with_requests_queued() {
    let limit = Duration::from_secs(1);
    let (show, pins) = mpsc::channel();
    let receiver = Arc::new(Receiver::with_limits(WAIT * 4, limit, move |pin| {
        show.send(pin.to_owned()).unwrap();
    }));
    let mut peer = connect(&receiver);
    let credentials = peer.pair(&pins);
    let mut channel = peer.verify(&credentials);
    let start = Instant::now();
    // Far more work than fits in the grant.
    let requests = encode("GET /info", 1, &[]).repeat(8000);
    let mut socket = peer.socket.try_clone().unwrap();
    socket.set_write_timeout(Some(limit * 4)).unwrap();
    let _ = socket.write_all(&channel.seal(&requests).unwrap());
    while !peer.server.is_finished() && start.elapsed() < limit * 4 {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(peer.server.is_finished(), "still open after expiry");
    assert!(peer.finish().is_err());
}

#[cfg(feature = "mirroring")]
#[path = "native/music.rs"]
mod music;

#[cfg(feature = "mirroring")]
mod mirroring {
    use super::*;
    use chacha20poly1305::{
        ChaCha20Poly1305, Nonce,
        aead::{Aead, KeyInit, Payload},
    };
    use cidermill_airplay::{
        audio::rtp::{PacketSealer, SyncPacket},
        time::{NtpTimestamp, RtpTimestamp},
    };
    use openplayd::{
        media::eld::EldDecoder,
        mirror::{OpenOutput, Outputs},
    };
    use plist::{Dictionary, Value};
    use std::{
        net::UdpSocket,
        sync::atomic::{AtomicBool, Ordering},
    };

    const URL: &str = "rtsp://127.0.0.1/7";
    const STREAM_ID: u64 = 1_234_567_890;
    const SOUND_KEY: [u8; 32] = [7; 32];

    /// Reports each write, and its own drop as an empty one.
    struct Sink(mpsc::Sender<Vec<u8>>, Arc<AtomicBool>);
    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.send(bytes.to_vec()).unwrap();
            Ok(bytes.len())
        }
        /// Fails once the test closes the window.
        fn flush(&mut self) -> io::Result<()> {
            match self.1.load(Ordering::SeqCst) {
                true => Err(io::ErrorKind::BrokenPipe.into()),
                false => Ok(()),
            }
        }
    }
    impl Drop for Sink {
        fn drop(&mut self) {
            let _ = self.0.send(Vec::new());
        }
    }

    struct Mirror {
        has_audio: bool,
        peer: Peer,
        channel: EncryptedTransport,
        keys: SessionKeys,
        clock: UdpSocket,
        output: mpsc::Receiver<Vec<u8>>,
        closed: Arc<AtomicBool>,
        heard: mpsc::Receiver<Vec<u8>>,
    }

    fn opens(sink: mpsc::Sender<Vec<u8>>) -> OpenOutput {
        opens_until(sink, Arc::default())
    }

    fn opens_until(sink: mpsc::Sender<Vec<u8>>, closed: Arc<AtomicBool>) -> OpenOutput {
        Box::new(move || Ok(Box::new(Sink(sink.clone(), closed.clone()))))
    }

    fn paired(grant: Duration) -> Mirror {
        paired_with(grant, |sink| Some(opens(sink)))
    }

    fn paired_with(
        grant: Duration,
        sound: impl FnOnce(mpsc::Sender<Vec<u8>>) -> Option<OpenOutput>,
    ) -> Mirror {
        paired_configured(grant, sound, |receiver| receiver)
    }

    fn paired_configured(
        grant: Duration,
        sound: impl FnOnce(mpsc::Sender<Vec<u8>>) -> Option<OpenOutput>,
        configure: impl FnOnce(Receiver) -> Receiver,
    ) -> Mirror {
        profiled(
            grant,
            sound,
            openplayd::output::video::Profile::MIRROR,
            configure,
            |_| {},
        )
    }
    fn profiled(
        grant: Duration,
        sound: impl FnOnce(mpsc::Sender<Vec<u8>>) -> Option<OpenOutput>,
        profile: openplayd::output::video::Profile,
        configure: impl FnOnce(Receiver) -> Receiver,
        observe: impl Fn(openplayd::output::video::stats::Report) + Send + Sync + 'static,
    ) -> Mirror {
        let (show, pins) = mpsc::channel();
        let (sink, output) = mpsc::channel();
        let (speaker, heard) = mpsc::channel();
        let sound = sound(speaker);
        let has_audio = sound.is_some();
        let closed = Arc::<AtomicBool>::default();
        let receiver = Receiver::with_limits(WAIT * 4, grant, move |pin| {
            show.send(pin.to_owned()).unwrap();
        })
        .with_mirror_profile(
            Outputs {
                video: opens_until(sink, closed.clone()),
                sound,
            },
            profile,
        )
        .unwrap();
        assert!(receiver.observe_video(observe));
        let receiver = configure(receiver);
        // Mirroring must work the same beside videos by URL.
        #[cfg(feature = "direct")]
        let receiver = receiver.with_direct(openplayd::direct::Outputs {
            decoder: "false".into(),
            picture: openplayd::direct::Picture {
                width: 2,
                height: 2,
                rate: 30,
            },
            video: Box::new(|| Err(io::ErrorKind::Unsupported.into())),
            sound: None,
            policy: openplayd::direct::Policy::public(),
            notice: Box::new(|_| {}),
        });
        let mut peer = connect(&Arc::new(receiver));
        let credentials = peer.pair(&pins);
        let keys = peer.verify_keys(&credentials);
        let clock = UdpSocket::bind("127.0.0.1:0").unwrap();
        clock.set_read_timeout(Some(WAIT)).unwrap();
        Mirror {
            has_audio,
            channel: EncryptedTransport::new(&keys),
            peer,
            keys,
            clock,
            output,
            closed,
            heard,
        }
    }

    fn body(entries: &[(&str, Value)]) -> Vec<u8> {
        let dict: Dictionary = entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        let mut out = Vec::new();
        Value::Dictionary(dict).to_writer_binary(&mut out).unwrap();
        out
    }

    fn entry(fields: &[(&str, Value)]) -> Dictionary {
        let own = |(key, value): &(&str, Value)| ((*key).to_owned(), value.clone());
        fields.iter().map(own).collect()
    }

    fn screen() -> Dictionary {
        entry(&[
            ("type", 110.into()),
            ("streamConnectionID", STREAM_ID.into()),
        ])
    }

    /// The fields doubletake's sender uses, not a request seen from Apple.
    fn sound() -> Dictionary {
        entry(&[
            ("type", 96.into()),
            ("ct", 8.into()),
            ("spf", 480.into()),
            ("sr", 44_100.into()),
            ("audioFormat", 0x100_0000.into()),
            ("controlPort", 6001.into()),
            ("shk", Value::Data(SOUND_KEY.to_vec())),
        ])
    }

    fn streams(entries: Vec<Dictionary>) -> Vec<u8> {
        let entries = entries.into_iter().map(Value::from).collect();
        body(&[("streams", Value::Array(entries))])
    }

    fn only(kind: u64) -> Vec<u8> {
        streams(vec![entry(&[("type", kind.into())])])
    }

    /// Each stream's type, data port and control port.
    fn ports(reply: &[u8]) -> Vec<(u64, u16, Option<u16>)> {
        let reply: Dictionary = plist::from_bytes(reply).unwrap();
        let entries = reply["streams"].as_array().unwrap().iter();
        entries
            .map(|entry| {
                let entry = entry.as_dictionary().unwrap();
                let number = |key| entry.get(key).and_then(Value::as_unsigned_integer);
                let port = |key| number(key).map(|port| u16::try_from(port).unwrap());
                let kind = number("type").unwrap();
                (kind, port("dataPort").unwrap(), port("controlPort"))
            })
            .collect()
    }

    /// 440 Hz left and 1 kHz right, made for these tests with Apple's encoder.
    fn tones() -> Vec<&'static [u8]> {
        let mut rest: &[u8] = include_bytes!("eld_tones.bin");
        let mut frames = Vec::new();
        while let Some((size, tail)) = rest.split_first_chunk() {
            let (frame, tail) = tail.split_at(u16::from_be_bytes(*size).into());
            frames.push(frame);
            rest = tail;
        }
        frames
    }

    /// Seals and sends the tones, and checks that their sound comes out.
    fn play(mirror: &Mirror, port: u16) {
        play_sealed(mirror, port, &SOUND_KEY);
    }

    fn play_sealed(mirror: &Mirror, port: u16, key: &[u8; 32]) {
        play_scaled(mirror, port, key, 1.0);
    }

    fn play_scaled(mirror: &Mirror, port: u16, key: &[u8; 32], scale: f64) {
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut sealer = PacketSealer::new(key);
        let mut decoder = EldDecoder::new().unwrap();
        for (sequence, frame) in (0_u8..).zip(tones()) {
            let mut header = [0; 12];
            header[..4].copy_from_slice(&[0x80, 96, 0, sequence]);
            header[4..8].copy_from_slice(&(u32::from(sequence) * 480).to_be_bytes());
            let packet = sealer.seal(&header, frame).unwrap();
            sender.send_to(&packet, ("127.0.0.1", port)).unwrap();
            let heard = mirror.heard.recv_timeout(WAIT).unwrap();
            let raw = decoder.decode(frame).unwrap();
            assert_eq!(heard.len(), raw.len());
            for (&sample, &original) in heard.as_chunks::<2>().0.iter().zip(raw.as_chunks::<2>().0)
            {
                let expected = f64::from(i16::from_le_bytes(original)) * scale;
                assert_eq!(
                    i16::from_le_bytes(sample),
                    expected.round() as i16,
                    "{sequence}"
                );
            }
        }
    }

    impl Mirror {
        fn send(&mut self, line: &str, body: &[u8]) -> (u16, Vec<u8>) {
            self.peer.sealed_body(&mut self.channel, line, body)
        }

        fn fairplay(&mut self) {
            for len in [16, 164] {
                let mut message = vec![0; len];
                message[4] = 3;
                assert_eq!(self.send("POST /fp-setup", &message).0, 200);
            }
        }

        fn session(&self) -> Vec<(&'static str, Value)> {
            let port = self.clock.local_addr().unwrap().port();
            vec![
                ("isScreenMirroringSession", true.into()),
                ("timingProtocol", "NTP".into()),
                ("timingPort", port.into()),
            ]
        }

        fn setup(&mut self, body: &[u8]) -> (u16, Vec<u8>) {
            self.send(&format!("SETUP {URL}"), body)
        }

        /// Up to the point where a stream can be requested.
        fn ready(&mut self) {
            self.fairplay();
            let session = body(&self.session());
            assert_eq!(self.setup(&session).0, 200);
        }

        /// The order of requests observed from a Mac, up to the video socket.
        fn start(&mut self) -> TcpStream {
            self.ready();
            assert_eq!(self.send("GET /info", &[]).0, 200);
            let volume = self.send(&format!("GET_PARAMETER {URL}"), b"volume\r\n");
            if self.has_audio {
                assert_eq!(volume, (200, b"volume: 0.0\r\n".to_vec()));
            } else {
                assert_eq!(volume, (503, Vec::new()));
            }
            assert_eq!(self.send(&format!("RECORD {URL}"), &[]).0, 200);
            let (status, reply) = self.setup(&streams(vec![screen()]));
            assert_eq!(status, 200);
            let [(110, port, None)] = ports(&reply)[..] else {
                panic!("unexpected streams");
            };
            TcpStream::connect(("127.0.0.1", port)).unwrap()
        }

        fn start_sound(&mut self) -> u16 {
            let (status, reply) = self.setup(&streams(vec![sound()]));
            assert_eq!(status, 200);
            let [(96, data, Some(control))] = ports(&reply)[..] else {
                panic!("unexpected streams");
            };
            assert_ne!(data, control);
            data
        }

        /// The key made from the pairing, for a stream id as the sender prints it.
        fn stream_key(&self, id: &str) -> [u8; 32] {
            let info = b"DataStream-Output-Encryption-Key";
            let salt = format!("DataStream-Salt{id}");
            let secret = &self.keys.shared_secret;
            let keys = SessionKeys::derive(secret, salt.as_bytes(), info, info);
            keys.unwrap().write_key
        }

        fn frame(&self, count: u64, nal: &[u8]) -> Vec<u8> {
            self.frame_of(count, &[nal])
        }

        fn frame_of(&self, count: u64, nals: &[&[u8]]) -> Vec<u8> {
            self.frame_at(count, 0, nals)
        }

        fn frame_at(&self, count: u64, timestamp: u64, nals: &[&[u8]]) -> Vec<u8> {
            let key = self.stream_key(&STREAM_ID.to_string());
            let sized = |nal: &&[u8]| [&(nal.len() as u32).to_be_bytes(), *nal].concat();
            let plain = nals.iter().map(sized).collect::<Vec<_>>().concat();
            let mut header = [0; 128];
            header[..4].copy_from_slice(&(plain.len() as u32 + 16).to_le_bytes());
            header[8..16].copy_from_slice(&timestamp.to_le_bytes());
            let mut nonce = [0; 12];
            nonce[4..].copy_from_slice(&count.to_le_bytes());
            let payload = Payload {
                msg: &plain,
                aad: &header,
            };
            let sealed = ChaCha20Poly1305::new(&key.into())
                .encrypt(&Nonce::from(nonce), payload)
                .unwrap();
            [&header[..], &sealed].concat()
        }

        fn refused(mut self, line: &str, body: &[u8], expected: u16) {
            assert_eq!(self.send(line, body).0, expected, "{line}");
            assert!(self.peer.finish().is_err());
            assert!(self.output.try_recv().is_err(), "an output was opened");
            assert!(self.heard.try_recv().is_err(), "a sound output was opened");
        }
    }

    #[cfg(unix)]
    #[test]
    fn owned_clear_exports_follow_admission_and_finish_before_teardown_reply() {
        use openplayd::export::{Exports, Options};
        use std::{fs, os::unix::fs::DirBuilderExt};
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("openplayd-owned-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let listener = UdpSocket::bind("127.0.0.1:0").unwrap();
        listener.set_read_timeout(Some(WAIT)).unwrap();
        let (errors, failures) = mpsc::channel();
        let options = Options {
            recording: Some("movie".into()),
            dacp: Some(openplayd::export::Dacp::File("controls".into())),
            video_dump: Some(("elementary".into(), None)),
            video_rtp: Some((listener.local_addr().unwrap(), 99)),
            ..Options::default()
        };
        let exports = Exports::new(&path, options, move |error| {
            let _ = errors.send(error);
        })
        .unwrap();
        let mut mirror = paired_configured(WAIT * 4, |_| None, |r| r.with_exports(exports));
        assert_eq!(path.read_dir().unwrap().count(), 0);
        let mut video = mirror.start();
        let nals: &[&[u8]] = &[
            &[0x67, 66, 0, 30, 244, 16, 108, 128],
            &[0x68, 1],
            &[0x65, 2],
        ];
        video.write_all(&mirror.frame_of(0, nals)).unwrap();
        assert_eq!(mirror.output.recv_timeout(WAIT).unwrap(), annex_b(nals));
        for nal in nals {
            let mut buf = [0; 1500];
            let size = listener.recv(&mut buf).unwrap();
            assert_eq!(buf[1] & 127, 99);
            assert_eq!(&buf[12..size], *nal)
        }
        let request =
            b"POST /feedback RTSP/1.0\r\nCSeq: 101\r\nDACP-ID: 00AB\r\nActive-Remote: 1234\r\n\r\n";
        assert_eq!(mirror.peer.send_sealed(&mut mirror.channel, request).0, 200);
        let deadline = std::time::Instant::now() + WAIT;
        while !path.join("controls").exists() {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5))
        }
        assert_eq!(fs::read(path.join("controls")).unwrap(), b"00AB\n1234\n");
        assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &[]).0, 200);
        assert!(!path.join("controls").exists());
        assert!(failures.try_recv().is_err());
        assert_eq!(
            fs::read(path.join("elementary.h264")).unwrap(),
            annex_b(nals)
        );
        let mp4 = fs::read(path.join("movie.1.h264.mp4")).unwrap();
        assert!(mp4.windows(4).any(|b| b == b"moov"));
        assert_eq!(path.read_dir().unwrap().count(), 2);
        mirror.peer.finish().unwrap();
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn carries_frames_to_the_output_until_teardown() {
        let mut mirror = paired(WAIT * 4);
        let mut video = mirror.start();
        assert_eq!(mirror.clock.recv_from(&mut [0; 64]).unwrap().0, 32);
        for (count, nal) in [[0x65, 1], [0x41, 2]].iter().enumerate() {
            let frame = mirror.frame(count as u64, nal);
            video.write_all(&frame).unwrap();
            let shown = mirror.output.recv_timeout(WAIT).unwrap();
            assert_eq!(shown, [&[0, 0, 0, 1], &nal[..]].concat());
        }
        assert_eq!(mirror.send("POST /feedback", &[]).0, 200);
        assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &[]).0, 200);
        // The worker is joined before the reply, so the output is gone already.
        assert_eq!(mirror.output.try_recv(), Ok(Vec::new()));
        assert_eq!(mirror.send("GET /info", &[]).0, 200);
        mirror.peer.finish().unwrap();
    }

    /// A clear parameter set packet and what the player gets. `level` stands in
    /// for a picture size, and `pps` for settings that need no new full picture.
    fn codec(level: u8, pps: u8) -> (Vec<u8>, Vec<u8>) {
        let (sps, pps) = ([0x67, 66, 0, level], [0x68, pps]);
        let head = [1, 66, 0, level, 0xff, 0xe1, 0, 4];
        let record = [&head[..], &sps, &[1, 0, 2], &pps].concat();
        let mut header = [0; 128];
        header[..4].copy_from_slice(&(record.len() as u32).to_le_bytes());
        header[4] = 1;
        ([&header[..], &record].concat(), annex_b(&[&sps, &pps]))
    }

    fn annex_b(nals: &[&[u8]]) -> Vec<u8> {
        let marked = |nal: &&[u8]| [&[0, 0, 0, 1], *nal].concat();
        nals.iter().map(marked).collect::<Vec<_>>().concat()
    }

    #[test]
    fn a_format_change_shows_nothing_until_the_next_full_picture() {
        const FULL: &[u8] = &[0x65, 1];
        const NEXT: &[u8] = &[0x41, 2];
        const INSIDE: &[u8] = &[0x67, 66, 0, 40];
        const PPS: &[u8] = &[0x68, 3];
        let mut mirror = paired(WAIT * 4);
        let mut video = mirror.start();
        let mut count = 0;
        // Parameter sets, then frames and what the player must get from each.
        type Nals<'a> = &'a [&'a [u8]];
        type Step<'a> = (u8, u8, &'a [(Nals<'a>, Nals<'a>)]);
        let steps: [Step; 7] = [
            (30, 1, &[(&[FULL], &[FULL]), (&[NEXT], &[NEXT])]),
            (30, 1, &[(&[NEXT], &[NEXT])]),
            (30, 2, &[(&[NEXT], &[NEXT])]),
            // Sets for later pictures can arrive inside a frame that is dropped.
            (
                31,
                2,
                &[
                    (&[NEXT], &[]),
                    (&[PPS], &[PPS]),
                    (&[PPS, NEXT], &[PPS]),
                    (&[FULL], &[FULL]),
                    (&[NEXT], &[NEXT]),
                ],
            ),
            (
                32,
                2,
                &[
                    (&[NEXT, INSIDE, PPS], &[INSIDE, PPS]),
                    (&[NEXT], &[]),
                    (&[FULL], &[FULL]),
                ],
            ),
            // Those are now current, so repeating them changes nothing.
            (40, 2, &[(&[NEXT], &[NEXT])]),
            (
                30,
                2,
                &[
                    (&[NEXT], &[]),
                    (&[INSIDE, FULL], &[INSIDE, FULL]),
                    (&[NEXT], &[NEXT]),
                ],
            ),
        ];
        for (level, pps, frames) in steps {
            let (packet, shown) = codec(level, pps);
            video.write_all(&packet).unwrap();
            assert_eq!(mirror.output.recv_timeout(WAIT).unwrap(), shown);
            for (sent, passed) in frames {
                video.write_all(&mirror.frame_of(count, sent)).unwrap();
                count += 1;
                if !passed.is_empty() {
                    let shown = mirror.output.recv_timeout(WAIT).unwrap();
                    assert_eq!(shown, annex_b(passed), "frame {count}");
                }
            }
        }
        assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &[]).0, 200);
        assert_eq!(mirror.output.try_recv(), Ok(Vec::new()));
        mirror.peer.finish().unwrap();
    }

    /// Found by QA: dropped frames never reached the player, so nothing noticed
    /// that its window had been closed.
    #[test]
    fn closing_the_window_while_waiting_for_a_full_picture_ends_the_session() {
        let mut mirror = paired(WAIT * 4);
        let mut video = mirror.start();
        let (packet, shown) = codec(30, 1);
        video.write_all(&packet).unwrap();
        assert_eq!(mirror.output.recv_timeout(WAIT).unwrap(), shown);
        mirror.closed.store(true, Ordering::SeqCst);
        video.write_all(&mirror.frame(0, &[0x41, 1])).unwrap();
        assert_eq!(mirror.output.recv_timeout(WAIT), Ok(Vec::new()));
        assert!(!matches!(mirror.peer.socket.read(&mut [0]), Ok(1..)));
        let _ = mirror.peer.finish();
    }

    enum Sent {
        Picture(u32),
        Sync(Duration),
        Sound(u16),
    }

    /// Sends a second of picture and sound in real time. As UxPlay describes,
    /// each sound frame leaves before the picture it belongs to, and the picture
    /// takes `delay` to arrive. Returns the middle of how many seconds after its
    /// picture each sound frame came out, or `None` if any frame was dropped.
    fn sound_after_picture(delay: Duration, with_sync: bool) -> Option<f64> {
        /// 170 ms, which UxPlay notes for this format.
        const LEAD: u32 = 7497;
        const SOUNDS: u16 = 90;
        let mut mirror = paired(WAIT * 4);
        let mut video = mirror.start();
        let (status, reply) = mirror.setup(&streams(vec![sound()]));
        assert_eq!(status, 200);
        let [(96, data, Some(control))] = ports(&reply)[..] else {
            panic!("unexpected streams");
        };
        let heard = std::mem::replace(&mut mirror.heard, mpsc::channel().1);
        let times = thread::spawn(move || {
            let sounds = heard.iter().take_while(|pcm| !pcm.is_empty());
            sounds.map(|_| Instant::now()).collect::<Vec<_>>()
        });

        let sample_time = |sample: u32| Duration::from_secs_f64(f64::from(sample) / 44_100.0);
        let picture_time = |frame: u32| Duration::from_secs(1) * frame / 30;
        let ntp = |at: Duration| {
            let fraction = (u64::from(at.subsec_nanos()) << 32) / 1_000_000_000;
            ((1000 + at.as_secs()) << 32) | fraction
        };
        let mut plan: Vec<_> = (0..36)
            .map(|frame| (picture_time(frame) + delay, Sent::Picture(frame)))
            .collect();
        // After the first picture, so that all sound has one to wait for.
        let after = delay + Duration::from_millis(30);
        plan.extend((0..SOUNDS).map(|frame| {
            let at = sample_time(u32::from(frame) * 480);
            (at + after, Sent::Sound(frame))
        }));
        if with_sync {
            let syncs = [0, 600].map(Duration::from_millis);
            plan.extend(syncs.map(|at| (at, Sent::Sync(at))));
        }
        plan.sort_by_key(|(at, _)| *at);

        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let send = |packet: &[u8], port| sender.send_to(packet, ("127.0.0.1", port)).unwrap();
        let (mut sealer, tones) = (PacketSealer::new(&SOUND_KEY), tones());
        let start = Instant::now();
        for (at, sent) in plan {
            thread::sleep((start + at).saturating_duration_since(Instant::now()));
            match sent {
                Sent::Picture(frame) => {
                    let nal: &[u8] = if frame == 0 { &[0x65, 1] } else { &[0x41, 1] };
                    let packet = mirror.frame_at(frame.into(), ntp(picture_time(frame)), &[nal]);
                    video.write_all(&packet).unwrap();
                }
                Sent::Sync(at) => {
                    let due = RtpTimestamp::new((at.as_secs_f64() * 44_100.0) as u32);
                    let next = due.wrapping_add(LEAD);
                    let clock = NtpTimestamp::from_bits(ntp(at));
                    let packet = SyncPacket::new(at.is_zero(), due, clock, next);
                    send(&packet.encode(), control);
                }
                Sent::Sound(frame) => {
                    let mut header = [0; 12];
                    header[..2].copy_from_slice(&[0x80, 96]);
                    header[2..4].copy_from_slice(&frame.to_be_bytes());
                    let sample = u32::from(frame) * 480 + LEAD;
                    header[4..8].copy_from_slice(&sample.to_be_bytes());
                    let tone = tones[usize::from(frame) % tones.len()];
                    send(&sealer.seal(&header, tone).unwrap(), data);
                }
            }
        }
        thread::sleep(Duration::from_millis(400));
        assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &[]).0, 200);
        let times = times.join().unwrap();
        if times.len() != usize::from(SOUNDS) {
            return None;
        }
        let mut apart: Vec<f64> = (0..)
            .zip(times)
            .map(|(frame, at)| {
                let shown = sample_time(frame * 480 + LEAD) + delay;
                (at - start).as_secs_f64() - shown.as_secs_f64()
            })
            .collect();
        apart.sort_by(f64::total_cmp);
        Some(apart[apart.len() / 2])
    }

    #[test]
    fn sound_comes_out_with_the_picture_from_the_same_moment() {
        // A stalled test machine can delay or drop frames, so allow another try.
        let check = |delay, with_sync, range: std::ops::Range<f64>| {
            let mut results = Vec::new();
            for _ in 0..3 {
                results.push(sound_after_picture(Duration::from_millis(delay), with_sync));
                if matches!(results.last(), Some(Some(apart)) if range.contains(apart)) {
                    println!("{delay} ms, sync {with_sync}: {results:?}");
                    return;
                }
            }
            panic!("{delay} ms, sync {with_sync}: {results:?}");
        };
        check(20, true, -0.005..0.03);
        check(120, true, -0.005..0.03);
        // Without sync packets sound plays on arrival, 140 ms before its picture.
        check(20, false, -0.15..-0.1);
    }

    #[test]
    fn a_forged_frame_ends_the_session_without_reaching_the_output() {
        let mut mirror = paired(WAIT * 4);
        let mut video = mirror.start();
        let mut frame = mirror.frame(0, &[0x65, 1]);
        *frame.last_mut().unwrap() ^= 1;
        video.write_all(&frame).unwrap();
        assert_eq!(mirror.output.recv_timeout(WAIT), Ok(Vec::new()));
        assert!(!matches!(mirror.peer.socket.read(&mut [0]), Ok(1..)));
        let _ = mirror.peer.finish();
    }

    #[test]
    fn grant_expiry_and_disconnect_release_the_output() {
        let mirror = {
            let mut mirror = paired(Duration::from_secs(1));
            let _video = mirror.start();
            assert_eq!(mirror.output.recv_timeout(WAIT), Ok(Vec::new()));
            mirror
        };
        assert!(mirror.peer.finish().is_err());

        let mut mirror = paired(WAIT * 4);
        let _video = mirror.start();
        mirror.peer.finish().unwrap();
        assert_eq!(mirror.output.try_recv(), Ok(Vec::new()));
    }

    #[test]
    fn refuses_steps_out_of_order_and_unsupported_sessions() {
        let setup = format!("SETUP {URL}");
        let mirror = paired(WAIT * 4);
        let session = body(&mirror.session());
        mirror.refused(&setup, &session, 400);
        paired(WAIT * 4).refused(&format!("RECORD {URL}"), &[], 400);
        paired(WAIT * 4).refused("POST /fp-setup", &[3; 164], 400);

        let mut mirror = paired(WAIT * 4);
        mirror.fairplay();
        mirror.refused(&setup, &streams(vec![screen()]), 400);

        for (key, value) in [
            ("ekey", Value::Data(vec![0; 72])),
            ("timingProtocol", "PTP".into()),
            ("isScreenMirroringSession", false.into()),
        ] {
            let mut mirror = paired(WAIT * 4);
            mirror.fairplay();
            let mut entries = mirror.session();
            entries.push((key, value));
            mirror.refused(&setup, &body(&entries), 501);
        }

        // Without a chosen sound output, sound is refused, not silently dropped.
        let mut mirror = paired_with(WAIT * 4, |_| None);
        mirror.ready();
        mirror.refused(&setup, &streams(vec![screen(), sound()]), 501);
    }

    #[test]
    fn suppressed_mirror_reports_latency_requests_one_fps_and_opens_no_window() {
        use openplayd::output::routing::{Routing, Video};
        use openplayd::output::video::{Capabilities, Profile, Route};
        let mut target = Profile::DIRECT.target();
        target.fps = 24;
        let profile = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
        for (video, seconds, expected, fps) in [
            (Video::Suppressed, 0.5, 500_000, 1),
            (Video::Null, 0.25, 250_000, 24),
        ] {
            let mut routing = Routing::default().with_latency(seconds).unwrap();
            routing.video = video;
            let mut mirror = profiled(
                WAIT * 4,
                |sink| Some(opens(sink)),
                profile,
                |receiver| receiver.with_routing(routing),
                |_| {},
            );
            let mut stream = mirror.start();
            let (status, body) = mirror.send("GET /info", &[]);
            assert_eq!(status, 200);
            let info: Dictionary = plist::from_bytes(&body).unwrap();
            let entry = |key: &str| info[key].as_array().unwrap()[0].as_dictionary().unwrap();
            assert_eq!(
                entry("audioLatencies")["outputLatencyMicros"].as_unsigned_integer(),
                Some(expected)
            );
            assert_eq!(entry("displays")["maxFPS"].as_unsigned_integer(), Some(fps));
            assert_eq!(
                entry("displays")["widthPixels"].as_unsigned_integer(),
                Some(u64::from(target.width))
            );
            let port = mirror.start_sound();
            for n in 0..10 {
                stream
                    .write_all(&mirror.frame(n, &[0x65, n as u8]))
                    .unwrap();
            }
            play(&mirror, port);
            assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &[]).0, 200);
            assert!(mirror.output.try_recv().is_err());
            assert_eq!(mirror.heard.try_recv(), Ok(Vec::new()));
        }
    }

    #[test]
    fn audio_resolution_does_not_fall_back_or_open_a_device_for_null() {
        use openplayd::output::routing::Sound;
        let absent = Sound::Device("missing".into()).select(|name| {
            assert_eq!(name.unwrap(), "missing");
            Err(io::ErrorKind::NotFound.into())
        });
        assert!(matches!(absent, Err(e) if e.kind() == io::ErrorKind::NotFound));
        assert!(Sound::Off.select(|_| panic!()).unwrap().is_none());
        let null = Sound::Null.select(|_| panic!()).unwrap().unwrap();
        null().unwrap().write_all(&[0; 4]).unwrap();
        for mode in [Sound::Default, Sound::Device("fixture".into())] {
            let (tx, rx) = mpsc::channel();
            let selected = mode
                .select(|name| {
                    assert_eq!(
                        name,
                        if mode == Sound::Default {
                            None
                        } else {
                            Some("fixture".as_ref())
                        }
                    );
                    Ok(opens(tx))
                })
                .unwrap()
                .unwrap();
            let mut out = selected().unwrap();
            for n in 0..10u8 {
                out.write_all(&[n; 4]).unwrap();
                assert_eq!(rx.try_recv().unwrap(), [n; 4]);
            }
        }
    }

    #[test]
    fn gain_curve_mirror_readback_matches_limited_pcm() {
        use openplayd::output::gain::Settings;
        let settings = Settings::from_fraction(0.5, -12.0)
            .unwrap()
            .with_curve(-30.0, 0.0, true)
            .unwrap();
        let mut mirror = paired_configured(
            WAIT * 4,
            |sink| Some(opens(sink)),
            |receiver| receiver.with_gain(settings),
        );
        mirror.ready();
        let get = format!("GET_PARAMETER {URL}");
        assert_eq!(
            mirror.send(&get, b"volume"),
            (200, b"volume: -12.0\r\n".to_vec())
        );
        let port = mirror.start_sound();
        assert_eq!(
            mirror.send(&get, b"volume"),
            (200, b"volume: -12.0\r\n".to_vec())
        );
        play_scaled(&mirror, port, &SOUND_KEY, 10f64.powf(-0.6));
    }

    #[test]
    fn volume_tracks_only_live_sound_and_scales_each_frame_once() {
        let set = format!("SET_PARAMETER {URL}");
        let get = format!("GET_PARAMETER {URL}");
        let mut silent = paired_with(WAIT * 4, |_| None);
        silent.ready();
        assert_eq!(silent.send(&set, b"volume: 0\r\n").0, 503);
        assert_eq!(silent.send(&get, b"volume\r\n").0, 503);

        let mut mirror = paired(WAIT * 4);
        mirror.ready();
        assert_eq!(mirror.send(&set, b"volume: -6\r\n").0, 503);
        let port = mirror.start_sound();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut sealer = PacketSealer::new(&SOUND_KEY);
        let mut decoder = EldDecoder::new().unwrap();
        for (sequence, frame) in (0_u8..).zip(tones()) {
            let db = [-6, -144, -6, 0, -30, -12][usize::from(sequence) % 6];
            assert_eq!(
                mirror.send(&set, format!("volume: {db}\r\n").as_bytes()).0,
                200
            );
            if sequence == 0 {
                for invalid in [
                    "-144.1",
                    "-31",
                    "0.1",
                    "NaN",
                    "inf",
                    "-2 dB",
                    "-1\r\nvolume: -2",
                    "",
                    "-1\0",
                ] {
                    assert_eq!(
                        mirror
                            .send(&set, format!("volume: {invalid}\r\n").as_bytes())
                            .0,
                        400
                    );
                }
            }
            assert_eq!(
                mirror.send(&get, b"volume\r\n"),
                (200, format!("volume: {db}.0\r\n").into_bytes())
            );
            let mut header = [0; 12];
            header[..4].copy_from_slice(&[0x80, 96, 0, sequence]);
            header[4..8].copy_from_slice(&(u32::from(sequence) * 480).to_be_bytes());
            let packet = sealer.seal(&header, frame).unwrap();
            sender.send_to(&packet, ("127.0.0.1", port)).unwrap();
            let heard = mirror.heard.recv_timeout(WAIT).unwrap();
            let raw = decoder.decode(frame).unwrap();
            assert_eq!(heard.len(), raw.len());
            let scale = if db <= -30 {
                0.0
            } else {
                10f64.powf(f64::from(db) / 20.0)
            };
            for (&sample, &original) in heard.as_chunks::<2>().0.iter().zip(raw.as_chunks::<2>().0)
            {
                let expected = f64::from(i16::from_le_bytes(original)) * scale;
                assert_eq!(i16::from_le_bytes(sample), expected.round() as i16);
            }
        }
        assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &only(96)).0, 200);
        assert_eq!(mirror.send(&set, b"volume: -6\r\n").0, 503);
    }

    #[test]
    fn plays_sound_alone_with_video_or_added_later() {
        let mut alone = paired(WAIT * 4);
        alone.ready();
        let port = alone.start_sound();
        play(&alone, port);
        alone.peer.finish().unwrap();
        assert_eq!(alone.heard.try_recv(), Ok(Vec::new()));

        let mut together = paired(WAIT * 4);
        together.ready();
        let (status, reply) = together.setup(&streams(vec![sound(), screen()]));
        assert_eq!(status, 200);
        let [(110, _, None), (96, port, Some(_))] = ports(&reply)[..] else {
            panic!("unexpected streams");
        };
        play(&together, port);

        let mut later = paired(WAIT * 4);
        let mut video = later.start();
        let port = later.start_sound();
        play(&later, port);
        let frame = later.frame(0, &[0x65, 1]);
        video.write_all(&frame).unwrap();
        let shown = later.output.recv_timeout(WAIT).unwrap();
        assert_eq!(shown, [0, 0, 0, 1, 0x65, 1]);
    }

    /// A Mac's request had these fields and no `shk`.
    #[test]
    fn plays_sound_sealed_with_the_pairing_key_when_none_is_sent() {
        for (id, printed) in [
            (Value::from(STREAM_ID), STREAM_ID.to_string()),
            (u64::MAX.into(), u64::MAX.to_string()),
            (u64::MAX.into(), "-1".to_owned()),
        ] {
            let mut mirror = paired(WAIT * 4);
            mirror.ready();
            let mut keyless = sound();
            keyless.remove("shk");
            keyless.insert("streamConnectionID".into(), id);
            let (status, reply) = mirror.setup(&streams(vec![keyless]));
            assert_eq!(status, 200);
            let [(96, port, Some(_))] = ports(&reply)[..] else {
                panic!("unexpected streams");
            };
            play_sealed(&mirror, port, &mirror.stream_key(&printed));
        }
    }

    #[test]
    fn teardown_stops_only_the_named_stream() {
        let teardown = format!("TEARDOWN {URL}");
        for (kind, other) in [(96, 110), (110, 96)] {
            let mut mirror = paired(WAIT * 4);
            let _video = mirror.start();
            mirror.start_sound();
            for kind in [kind, other] {
                assert_eq!(mirror.send(&teardown, &only(kind)).0, 200);
                // The worker is joined before the reply. Nothing else has ended.
                let (ended, running) = match kind {
                    96 => (&mirror.heard, &mirror.output),
                    _ => (&mirror.output, &mirror.heard),
                };
                assert_eq!(ended.try_recv(), Ok(Vec::new()), "{kind}");
                assert!(running.try_recv().is_err(), "{kind}");
            }
            // The session is still there, so a stream can start again.
            mirror.start_sound();
            assert_eq!(mirror.send(&teardown, &[]).0, 200);
            assert_eq!(mirror.heard.try_recv(), Ok(Vec::new()));
        }
    }

    #[test]
    fn grant_expiry_and_a_failed_output_end_the_sound() {
        let mut mirror = paired(Duration::from_secs(1));
        mirror.ready();
        mirror.start_sound();
        assert_eq!(mirror.heard.recv_timeout(WAIT), Ok(Vec::new()));
        assert!(mirror.peer.finish().is_err());

        // Video opens first, so it has to be closed when sound cannot open.
        let mut mirror = paired_with(WAIT * 4, |_| {
            Some(Box::new(|| Err(io::ErrorKind::NotFound.into())))
        });
        mirror.ready();
        assert_eq!(mirror.setup(&streams(vec![screen(), sound()])).0, 503);
        assert_eq!(mirror.output.recv_timeout(WAIT), Ok(Vec::new()));
        assert!(mirror.peer.finish().is_err());
    }

    #[test]
    fn refuses_unsupported_sound_before_opening_any_output() {
        let setup = format!("SETUP {URL}");
        let changes: [(&str, Option<Value>, u16); 9] = [
            ("ct", Some(2.into()), 501),
            ("spf", Some(352.into()), 501),
            ("audioFormat", Some(0x40000.into()), 501),
            ("streamConnections", Some(Dictionary::new().into()), 501),
            ("ct", None, 400),
            ("spf", Some("480".into()), 400),
            ("audioFormat", None, 400),
            ("shk", None, 400),
            ("shk", Some(Value::Data(vec![7; 31])), 400),
        ];
        for (key, value, status) in changes {
            let mut changed = sound();
            match value {
                Some(value) => changed.insert(key.to_owned(), value),
                None => changed.remove(key),
            };
            let mut mirror = paired(WAIT * 4);
            mirror.ready();
            mirror.refused(&setup, &streams(vec![screen(), changed]), status);
        }
        for (entries, status) in [
            (vec![sound(), sound()], 400),
            (vec![screen(), sound(), screen()], 501),
            (vec![], 501),
        ] {
            let mut mirror = paired(WAIT * 4);
            mirror.ready();
            mirror.refused(&setup, &streams(entries), status);
        }

        let mut mirror = paired(WAIT * 4);
        mirror.ready();
        mirror.start_sound();
        assert_eq!(mirror.setup(&streams(vec![sound()])).0, 400);
        assert_eq!(mirror.heard.recv_timeout(WAIT), Ok(Vec::new()));
        assert!(mirror.peer.finish().is_err());
    }

    #[test]
    fn profile_feedback_does_not_change_local_delivery_or_end_the_picture() {
        use openplayd::output::video::{Capabilities, Profile, Route};
        for enabled in [false, true] {
            let mut target = Profile::MIRROR.target();
            target.sender_reports = enabled;
            let profile = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
            let (tx, rx) = mpsc::sync_channel(1);
            let mut mirror = profiled(
                WAIT * 4,
                |_| None,
                profile,
                |r| r,
                move |r| {
                    let _ = tx.try_send(r);
                },
            );
            let mut video = mirror.start();
            for report in [
                body(&[("fps", 24.0.into())]),
                vec![1; 513],
                body(&[("fps", 999.into())]),
            ] {
                assert_eq!(mirror.send("POST /feedback", &report).0, 200);
            }
            for payload in [body(&[("fps", 23.into())]), vec![0; 513]] {
                let mut header = [0u8; 128];
                header[..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
                header[4] = 5;
                video.write_all(&header).unwrap();
                video.write_all(&payload).unwrap();
            }
            video.write_all(&mirror.frame(0, &[0x65, 1])).unwrap();
            assert!(!mirror.output.recv_timeout(WAIT).unwrap().is_empty());
            assert_eq!(mirror.send(&format!("TEARDOWN {URL}"), &[]).0, 200);
            let summary = rx.recv_timeout(WAIT).unwrap();
            assert_eq!(
                (
                    summary.local.received,
                    summary.local.submitted,
                    summary.local.presented
                ),
                (1, 1, 0)
            );
            assert_eq!(summary.sender_fps, enabled.then_some(23.0));
            assert_eq!(summary.sender_reports, 2 * u64::from(enabled));
            mirror.peer.finish().unwrap();
        }
    }

    #[test]
    fn high_refresh_info_uses_selected_period_not_preference_or_frame_rate() {
        use openplayd::output::video::{Capabilities, Profile, Route};
        let mut target = Profile::MIRROR.target();
        target.refresh_hz = 240;
        target.fps = 24;
        for selected in [240, 144, 120, 60] {
            let caps = Capabilities {
                refresh_hz: selected,
                ..Capabilities::PLAYER
            };
            let profile = target
                .resolve_display(Route::Mirror, caps, &[selected])
                .unwrap();
            let receiver = Receiver::new(|_| {})
                .with_mirror_profile(
                    Outputs {
                        video: Box::new(|| panic!("info must not open a display")),
                        sound: None,
                    },
                    profile,
                )
                .unwrap();
            let mut peer = connect(&Arc::new(receiver));
            let info: Dictionary = plist::from_bytes(&peer.request("GET /info", &[]).1).unwrap();
            let screen = info["displays"].as_array().unwrap()[0]
                .as_dictionary()
                .unwrap();
            assert_eq!(screen["maxFPS"].as_unsigned_integer(), Some(24));
            assert_eq!(
                screen["refreshRate"].as_real(),
                Some(1.0 / f64::from(selected))
            );
            peer.finish().unwrap();
        }
    }

    #[test]
    fn profile_reaches_info_without_advertising_another_codec() {
        use openplayd::output::video::{Capabilities, Profile, Route};
        let mut target = Profile::DIRECT.target();
        target.fps = 24;
        target.overscan = true;
        let profile = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
        let receiver = Receiver::new(|_| {})
            .with_mirror_profile(
                Outputs {
                    video: Box::new(|| panic!("info must not allocate a window")),
                    sound: None,
                },
                profile,
            )
            .unwrap();
        let mut peer = connect(&Arc::new(receiver));
        let info: Dictionary = plist::from_bytes(&peer.request("GET /info", &[]).1).unwrap();
        let screen = info["displays"].as_array().unwrap()[0]
            .as_dictionary()
            .unwrap();
        assert_eq!(screen["widthPixels"].as_unsigned_integer(), Some(1280));
        assert_eq!(screen["heightPixels"].as_unsigned_integer(), Some(720));
        assert_eq!(screen["maxFPS"].as_unsigned_integer(), Some(24));
        assert_eq!(screen["refreshRate"].as_real(), Some(1.0 / 60.0));
        assert_eq!(screen["overscanned"].as_boolean(), Some(true));
        assert_eq!(
            info["features"].as_unsigned_integer(),
            Some(0x1_4100_4000_4080)
        );
        let claim = b"features=0x40004080,0x14100";
        assert!(
            info["txtAirPlay"]
                .as_data()
                .unwrap()
                .windows(claim.len())
                .any(|part| part == claim)
        );
    }

    #[test]
    fn unsupported_screen_profile_opens_neither_output() {
        for (name, value) in [
            ("videoCodec", Value::from("hevc")),
            ("widthPixels", 3840.into()),
            ("maxFPS", 256.into()),
        ] {
            let mut mirror = paired(WAIT * 4);
            mirror.ready();
            let mut video = screen();
            video.insert(name.into(), value);
            mirror.refused(&format!("SETUP {URL}"), &streams(vec![sound(), video]), 501);
        }
    }

    #[test]
    fn advertises_sound_only_with_a_sound_output() {
        let none = || -> OpenOutput { Box::new(|| Err(io::ErrorKind::Unsupported.into())) };
        for (sound, features, claim) in [
            (None, 0x1_4100_4000_4080_u64, "features=0x40004080,0x14100"),
            (
                Some(none()),
                0x1_4100_4020_4280,
                "features=0x40204280,0x14100",
            ),
        ] {
            let video = none();
            let receiver = Receiver::new(|_| {}).with_mirroring(Outputs { video, sound });
            let mut peer = connect(&Arc::new(receiver));
            let info: Dictionary = plist::from_bytes(&peer.request("GET /info", &[]).1).unwrap();
            assert_eq!(info["features"].as_unsigned_integer(), Some(features));
            let txt = info["txtAirPlay"].as_data().unwrap();
            let mut parts = txt.windows(claim.len());
            assert!(parts.any(|part| part == claim.as_bytes()), "{claim}");
        }
    }

    #[test]
    fn describes_a_display_and_draws_fresh_short_pins() {
        let (show, pins) = mpsc::channel();
        let (copy, copies) = mpsc::channel();
        let receiver = Receiver::new(move |pin| {
            show.send(pin.to_owned()).unwrap();
            copy.send(pin.to_owned()).unwrap();
        })
        .with_mirroring(Outputs {
            video: Box::new(|| Err(io::ErrorKind::Unsupported.into())),
            sound: Some(Box::new(|| Err(io::ErrorKind::Unsupported.into()))),
        });
        let receiver = Arc::new(receiver);
        let mut peer = connect(&receiver);
        let info: Dictionary = plist::from_bytes(&peer.request("GET /info", &[]).1).unwrap();
        // A real Mac pairs, then gives up before asking for video without this.
        let displays = info["displays"].as_array().unwrap();
        let display = displays[0].as_dictionary().unwrap();
        assert_eq!(displays.len(), 1);
        assert_eq!(display["widthPixels"].as_unsigned_integer(), Some(1920));
        assert_eq!(display["heightPixels"].as_unsigned_integer(), Some(1080));
        drop(peer);

        let mut seen = std::collections::HashSet::new();
        for _ in 0..8 {
            // Pairing spends the PIN, so the next connection must draw again.
            connect(&receiver).pair(&pins);
            let pin = copies.recv_timeout(WAIT).unwrap();
            assert!(pin.len() == 4 && pin.bytes().all(|b| b.is_ascii_digit()));
            seen.insert(pin);
        }
        assert!(seen.len() > 1, "PINs must not repeat for the whole process");
    }

    #[test]
    fn a_receiver_without_mirroring_refuses_fairplay() {
        let (receiver, pins) = receiver();
        let mut peer = connect(&receiver);
        let credentials = peer.pair(&pins);
        let mut channel = peer.verify(&credentials);
        let refused = peer.sealed_body(&mut channel, "POST /fp-setup", &[3; 16]);
        assert_eq!(refused.0, 501);
        assert!(peer.finish().is_err());
    }
}

#[cfg(unix)]
#[path = "fixtures/trust.rs"]
mod trust_fixture;

#[cfg(unix)]
#[test]
fn persistent_restart_and_external_forget_close_an_idle_encrypted_owner() {
    use openplayd::auth::trust::Store;
    use trust_fixture::{Private, Vault};
    let dir = Private::new();
    let vault = Vault::default();
    let open = || Store::open(&dir.0, &vault).unwrap();
    let (credentials, info) = {
        let (show, pins) = mpsc::channel();
        let receiver = Arc::new(
            Receiver::new(move |pin| show.send(pin.to_owned()).unwrap())
                .with_name("Lounge TV")
                .unwrap()
                .with_trust(open()),
        );
        let mut first = connect(&receiver);
        let info = first.request("GET /info", &[]);
        let description: plist::Dictionary = plist::from_bytes(&info.1).unwrap();
        assert_eq!(description["name"].as_string(), Some("Lounge TV"));
        let credentials = first.pair(&pins);
        first.finish().unwrap();
        (credentials, info)
    };
    let receiver = Arc::new(
        Receiver::new(|_| panic!("unexpected PIN"))
            .with_trust(open())
            .with_name("Lounge TV")
            .unwrap(),
    );
    let mut second = connect(&receiver);
    let mut channel = second.verify(&credentials);
    assert!(second.sealed(&mut channel, "GET /info") == info);
    let operator = open();
    let handles = operator.list().unwrap();
    operator.forget(&handles[0]).unwrap();
    let start = Instant::now();
    assert_eq!(second.socket.read(&mut [0]).unwrap(), 0);
    assert!(second.finish().is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
}
