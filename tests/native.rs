//! Native admission over loopback TCP. The peer is the provider crate's own
//! sender, so this shows self-consistency, not Apple interoperability.
use cidermill_airplay::{
    OsRng, Tlv8,
    cipher::EncryptedTransport,
    pairing::{HapCredentials, PairSetup, PairSetupStep, PairVerify},
    pairing::{SetupMode, SetupSecrets, Step},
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
        self.seq += 1;
        let request = channel.seal(&encode(line, self.seq, &[])).unwrap();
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
        let mut sender = PairVerify::with_credentials(credentials, &mut OsRng).unwrap();
        let m2 = self.exchange("POST /pair-verify", &sender.start().unwrap().encode());
        let Step::Send(m3) = sender.handle(&m2).unwrap() else {
            panic!("the sender must still prove itself");
        };
        let m4 = self.exchange("POST /pair-verify", &m3.encode());
        let Step::Done(keys) = sender.handle(&m4).unwrap() else {
            panic!("pair-verify must finish");
        };
        EncryptedTransport::new(&keys)
    }

    fn finish(self) -> io::Result<()> {
        drop(self.socket);
        self.server.join().unwrap()
    }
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
    assert_eq!(info["statusFlags"].as_unsigned_integer(), Some(0x208));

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
