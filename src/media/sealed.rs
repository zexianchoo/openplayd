//! Mirrored video sealed with a key derived from the pairing.
//!
//! Used when a sender's session `SETUP` carries no wrapped key. Each frame is
//! ChaCha20-Poly1305 with its header as associated data and the frame count as
//! nonce. The format follows AirMirror (MIT) and was observed from a Mac.
use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use cidermill_airplay::{
    mirror::{
        HEADER_LEN, PacketHeader, PayloadKind,
        avc::{AvcConfig, NAL_IDR, NAL_PPS, NAL_SPS, START_CODE, nal_type, split_avcc},
    },
    pairing::SessionKeys,
};

/// Largest accepted payload, checked before the payload is buffered.
pub const PACKET_LIMIT: usize = 4 * 1024 * 1024;

const INFO: &[u8] = b"DataStream-Output-Encryption-Key";

/// Why a stream stopped. Never carries sender bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Header,
    TooLarge,
    /// Wrong key, changed bytes, or a missing or repeated frame.
    Unauthenticated,
    /// Authenticated, but not H.264 as this receiver reads it.
    Format,
    /// An earlier packet already stopped this stream.
    Stopped,
}

/// One packet, with H.264 rewritten to Annex B. Not `Debug`: it is screen content.
pub enum Packet {
    Frame {
        /// The sender's clock: seconds with a 32-bit fraction.
        timestamp: u64,
        /// Whether the picture itself can be decoded alone, whatever its header says.
        idr: bool,
        /// A sequence set sent inside the frame.
        sps: Option<Vec<u8>>,
        /// Only the parameter sets inside the frame, for when its picture is dropped.
        sets: Vec<u8>,
        annex_b: Vec<u8>,
    },
    /// Parameter sets. These arrive in the clear and are not authenticated.
    Codec {
        /// The sequence set alone, which carries the picture size.
        sps: Vec<u8>,
        annex_b: Vec<u8>,
    },
    /// Small clear performance report. Never interpret as media or trust
    /// it for scheduling. Oversized reports stay opaque.
    Performance(Vec<u8>),
    Other,
}

/// The keys a sender may use for a stream whose `SETUP` carries none. The id is
/// salted as decimal text. Senders may print it signed, which differs from 2^63
/// up, so the first packet picks the key that opens it.
pub fn stream_keys(keys: &SessionKeys, stream_id: u64) -> Option<Vec<[u8; 32]>> {
    let mut ids = vec![stream_id.to_string()];
    if stream_id > i64::MAX as u64 {
        ids.push(stream_id.cast_signed().to_string());
    }
    ids.iter()
        .map(|id| {
            let salt = format!("DataStream-Salt{id}");
            SessionKeys::derive(&keys.shared_secret, salt.as_bytes(), INFO, INFO)
                .map(|derived| derived.write_key)
        })
        .collect::<Result<_, _>>()
        .ok()
}

/// Opens one stream in order. Push at most one socket read between calls to
/// `next_packet` that return `Ok(None)`, so the buffer stays bounded.
pub struct SealedVideo {
    ciphers: Vec<ChaCha20Poly1305>,
    buffer: Vec<u8>,
    frames: u64,
    stopped: bool,
}

impl SealedVideo {
    /// `None` if the key cannot be derived.
    pub fn new(keys: &SessionKeys, stream_id: u64) -> Option<Self> {
        let ciphers = stream_keys(keys, stream_id)?
            .iter()
            .map(|key| ChaCha20Poly1305::new(key.into()))
            .collect();
        Some(Self {
            ciphers,
            buffer: Vec::new(),
            frames: 0,
            stopped: false,
        })
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if !self.stopped {
            self.buffer.extend_from_slice(bytes);
        }
    }

    /// The next whole packet, or `Ok(None)` if more bytes are needed. Any error
    /// ends the stream, because a skipped frame would break the nonce order.
    pub fn next_packet(&mut self) -> Result<Option<Packet>, Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        self.advance().inspect_err(|_| {
            self.stopped = true;
            self.buffer = Vec::new();
            self.ciphers.clear();
        })
    }

    fn advance(&mut self) -> Result<Option<Packet>, Error> {
        if self.buffer.len() < HEADER_LEN {
            return Ok(None);
        }
        let header = PacketHeader::decode(&self.buffer).map_err(|_| Error::Header)?;
        let length = header.payload_len as usize;
        if length > PACKET_LIMIT {
            return Err(Error::TooLarge);
        }
        if self.buffer.len() < HEADER_LEN + length {
            return Ok(None);
        }
        let packet: Vec<u8> = self.buffer.drain(..HEADER_LEN + length).collect();
        let (aad, msg) = packet.split_at(HEADER_LEN);
        Ok(Some(match header.kind {
            PayloadKind::Video => frame(header.timestamp, &self.open(aad, msg)?)?,
            PayloadKind::CodecConfig => {
                let config = AvcConfig::parse(msg).map_err(|_| Error::Format)?;
                Packet::Codec {
                    annex_b: config.annex_b(),
                    sps: config.sps,
                }
            }
            _ if aad.get(4) == Some(&5) && msg.len() <= 512 => Packet::Performance(msg.to_vec()),
            _ => Packet::Other,
        }))
    }

    fn open(&mut self, aad: &[u8], msg: &[u8]) -> Result<Vec<u8>, Error> {
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.frames.to_le_bytes());
        let nonce = Nonce::from(nonce);
        let (at, plain) = self
            .ciphers
            .iter()
            .enumerate()
            .find_map(|(at, c)| Some((at, c.decrypt(&nonce, Payload { msg, aad }).ok()?)))
            .ok_or(Error::Unauthenticated)?;
        if self.ciphers.len() > 1 {
            self.ciphers = vec![self.ciphers.swap_remove(at)];
        }
        self.frames += 1;
        Ok(plain)
    }
}

fn frame(timestamp: u64, avcc: &[u8]) -> Result<Packet, Error> {
    let mut annex_b = Vec::with_capacity(avcc.len());
    let (mut idr, mut sps, mut sets) = (false, None, Vec::new());
    for nal in split_avcc(avcc).map_err(|_| Error::Format)? {
        annex_b.extend_from_slice(&START_CODE);
        annex_b.extend_from_slice(nal);
        match nal_type(nal) {
            Some(NAL_IDR) => idr = true,
            Some(NAL_SPS) => sps = Some(nal.to_vec()),
            _ => {}
        }
        if matches!(nal_type(nal), Some(NAL_SPS | NAL_PPS)) {
            sets.extend_from_slice(&START_CODE);
            sets.extend_from_slice(nal);
        }
    }
    Ok(Packet::Frame {
        timestamp,
        idr,
        sps,
        sets,
        annex_b,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two packets sealed by AirMirror's Python sender (MIT) from a synthetic
    // secret, bytes 0..32, with stream id 1234567890.
    const ID: u64 = 1_234_567_890;
    const IDR: &str = "18000000001000000700000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000007669eed9f2a16623a3e584992bad1e3abad27f46ff0f21cf";
    const DELTA: &str = "1c00000000000000080000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000a849abdc1d13fadf47d6dd3180030ce50dbd7bc135a403971278bc23";

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn video(id: u64) -> SealedVideo {
        let secret: Vec<u8> = (0..32).collect();
        let keys = SessionKeys::derive(&secret, b"s", b"w", b"r").unwrap();
        SealedVideo::new(&keys, id).unwrap()
    }

    fn first_error(id: u64, wire: &[u8]) -> Error {
        let mut video = video(id);
        video.push(wire);
        loop {
            match video.next_packet() {
                Ok(Some(_)) => {}
                Ok(None) => panic!("wanted an error"),
                Err(error) => {
                    video.push(&unhex(IDR));
                    assert_eq!(video.next_packet().err(), Some(Error::Stopped));
                    return error;
                }
            }
        }
    }

    #[test]
    fn opens_frames_from_an_independent_sender_byte_by_byte() {
        let mut video = video(ID);
        let mut seen = Vec::new();
        for byte in [unhex(IDR), unhex(DELTA)].concat() {
            video.push(&[byte]);
            if let Some(Packet::Frame { idr, annex_b, .. }) = video.next_packet().unwrap() {
                assert!(annex_b.starts_with(&START_CODE));
                seen.push(idr);
            }
        }
        assert_eq!(seen, [true, false]);
    }

    #[test]
    fn stops_on_a_wrong_key_changed_bytes_or_frame_order() {
        let (idr, delta) = (unhex(IDR), unhex(DELTA));
        let mut header = idr.clone();
        header[9] ^= 1;
        let mut payload = idr.clone();
        *payload.last_mut().unwrap() ^= 1;
        for (id, wire) in [
            (1, idr.clone()),
            (ID, header),
            (ID, payload),
            (ID, delta),
            (ID, [idr.clone(), idr].concat()),
        ] {
            assert_eq!(first_error(id, &wire), Error::Unauthenticated);
        }
    }

    #[test]
    fn refuses_an_oversized_packet_from_its_header_alone() {
        let mut header = unhex(IDR)[..HEADER_LEN].to_vec();
        let length = u32::try_from(PACKET_LIMIT + 1).unwrap();
        header[..4].copy_from_slice(&length.to_le_bytes());
        assert_eq!(first_error(ID, &header), Error::TooLarge);
    }

    #[test]
    fn accepts_a_stream_id_salted_as_signed_text() {
        let secret: Vec<u8> = (0..32).collect();
        let key = SessionKeys::derive(&secret, b"DataStream-Salt-1", INFO, INFO).unwrap();
        let header = &unhex(IDR)[..HEADER_LEN];
        let mut header = header.to_vec();
        let plain = [0, 0, 0, 2, 0x65, 0x80];
        header[..4].copy_from_slice(&(plain.len() as u32 + 16).to_le_bytes());
        let sealed = ChaCha20Poly1305::new(&key.write_key.into())
            .encrypt(
                &Nonce::from([0; 12]),
                Payload {
                    msg: &plain,
                    aad: &header,
                },
            )
            .unwrap();
        let mut video = video(u64::MAX);
        video.push(&[header, sealed].concat());
        let Ok(Some(Packet::Frame { annex_b, .. })) = video.next_packet() else {
            panic!("wanted a frame");
        };
        assert_eq!(annex_b, [0, 0, 0, 1, 0x65, 0x80]);
    }
}
