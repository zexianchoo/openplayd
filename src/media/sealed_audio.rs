//! Mirrored audio sealed with the key from its own `SETUP`, or from the pairing.
//!
//! For a sender that supplies no wrapped session key. Each datagram is RTP,
//! sealed with ChaCha20-Poly1305 under a 32-byte key. The timestamp and
//! SSRC are the associated data, and the nonce trails the tag. The format
//! follows doubletake 3c768321 (LGPL-3.0) and cidermill-airplay 0.10.0, which
//! agree. A Mac used it with a key from the pairing, and repeated whole packets.
//! This is a new implementation.
//!
//! The sequence number and redundancy headers are not authenticated. Changing
//! them in transit can drop or misplace audio, but not forge it.
use super::RtpPacket;
use crate::wire::{Reader, Truncated};
use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use std::collections::VecDeque;

/// Largest accepted datagram. The known senders stay within 1472 bytes.
pub const DATAGRAM_LIMIT: usize = 2048;
/// Most earlier frames one datagram may repeat. The known sender repeats two.
pub const HISTORY_LIMIT: usize = 8;

const HEADER: usize = 12;
const NONCE: usize = 8;
const PRIMARY: u8 = 96;
/// RFC 2198: earlier frames, then the current one.
const REDUNDANT: u8 = 97;
/// Resent packets on the control port, with the marker bit.
const RESENT: [u8; 2] = [0x80, 0xd6];
/// Frames remembered so that a redundant copy is returned only once.
const REMEMBERED: usize = 64;

/// Why one datagram was dropped. The stream can continue. Never carries sender
/// bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    TooLarge,
    Truncated,
    /// Not RTP as these senders write it, or an unknown payload type.
    Header,
    /// Wrong key or changed bytes.
    Unauthenticated,
    /// The nonce was already used, or is too old to tell.
    Replayed,
    /// Authenticated, but its redundancy headers do not fit the contents.
    Format,
}

impl From<Truncated> for Error {
    fn from(_: Truncated) -> Self {
        Self::Truncated
    }
}

/// One encoded frame. Not `Debug`: it is the user's audio.
pub struct Frame {
    pub sequence: u16,
    pub timestamp: u32,
    pub payload: Vec<u8>,
}

impl Frame {
    /// For `Audio::push`, which restores the order.
    pub fn rtp(&self) -> RtpPacket<'_> {
        RtpPacket {
            sequence: self.sequence,
            timestamp: self.timestamp,
            payload: &self.payload,
        }
    }
}

/// Opens one stream's datagrams in any order.
pub struct SealedAudio {
    ciphers: Vec<ChaCha20Poly1305>,
    nonces: Window,
    recent: VecDeque<(u16, u32)>,
}

impl SealedAudio {
    /// `keys` are the possible keys of a type 96 stream: `shk` from its `SETUP`,
    /// or those from the pairing. The first packet that opens picks one.
    pub fn new(keys: &[[u8; 32]]) -> Self {
        Self {
            ciphers: keys
                .iter()
                .map(|key| ChaCha20Poly1305::new(key.into()))
                .collect(),
            nonces: Window::default(),
            recent: VecDeque::with_capacity(REMEMBERED),
        }
    }

    /// Opens a datagram from the data port. Returns the frames not returned
    /// recently, oldest first, so the list is empty if all were repeats.
    pub fn open(&mut self, datagram: &[u8]) -> Result<Vec<Frame>, Error> {
        if datagram.len() > DATAGRAM_LIMIT {
            return Err(Error::TooLarge);
        }
        let mut reader = Reader::new(datagram);
        let kind = match reader.take(2)? {
            [0x80, kind] => kind & 0x7f,
            _ => return Err(Error::Header),
        };
        let sequence = reader.read_u16_be()?;
        let timestamp = reader.read_u32_be()?;
        reader.take(4)?; // SSRC, authenticated below.
        let history = match kind {
            PRIMARY => Vec::new(),
            REDUNDANT => history(&mut reader)?,
            _ => return Err(Error::Header),
        };
        let clear = match kind {
            REDUNDANT => HEADER + 4 * history.len() + 1,
            _ => HEADER,
        };
        let (msg, counter) = datagram[clear..]
            .split_last_chunk::<NONCE>()
            .ok_or(Error::Truncated)?;
        let count = u64::from_le_bytes(*counter);
        if !self.nonces.is_new(count) {
            return Err(Error::Replayed);
        }
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(counter);
        let aad = &datagram[4..HEADER];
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
        self.nonces.mark(count);

        let mut plain = Reader::new(&plain);
        let mut frames = Vec::with_capacity(history.len() + 1);
        let mut left = msg.len() - 16; // The tag was present, or it did not open.
        // Sequence numbers follow block order. Offsets only place it in time.
        for (back, (offset, len)) in (1..=history.len() as u16).rev().zip(history) {
            frames.push(Frame {
                sequence: sequence.wrapping_sub(back),
                timestamp: timestamp.wrapping_sub(offset),
                payload: plain.take(len).map_err(|_| Error::Format)?.to_vec(),
            });
            left -= len;
        }
        if left == 0 {
            return Err(Error::Format);
        }
        frames.push(Frame {
            sequence,
            timestamp,
            payload: plain.take(left)?.to_vec(),
        });
        frames.retain(|frame| self.first_time(frame));
        Ok(frames)
    }

    /// Opens a resent packet from the control port, which wraps the original.
    pub fn open_resent(&mut self, datagram: &[u8]) -> Result<Vec<Frame>, Error> {
        let (head, original) = datagram.split_at_checked(4).ok_or(Error::Truncated)?;
        if head[..2] != RESENT {
            return Err(Error::Header);
        }
        self.open(original)
    }

    fn first_time(&mut self, frame: &Frame) -> bool {
        let id = (frame.sequence, frame.timestamp);
        if self.recent.contains(&id) {
            return false;
        }
        if self.recent.len() == REMEMBERED {
            self.recent.pop_front();
        }
        self.recent.push_back(id);
        true
    }
}

/// Reads the clear RFC 2198 headers as (timestamp offset, length).
fn history(reader: &mut Reader<'_>) -> Result<Vec<(u32, usize)>, Error> {
    let mut blocks = Vec::new();
    loop {
        let kind = reader.take(1)?[0];
        if kind & 0x7f != PRIMARY {
            return Err(Error::Header);
        }
        if kind & 0x80 == 0 {
            return Ok(blocks);
        }
        let rest = reader.take(3)?;
        let bits = u32::from_be_bytes([0, rest[0], rest[1], rest[2]]);
        let (offset, len) = (bits >> 10, (bits & 0x3ff) as usize);
        if offset == 0 || len == 0 || blocks.len() == HISTORY_LIMIT {
            return Err(Error::Header);
        }
        blocks.push((offset, len));
    }
}

/// Which of the latest nonces were used. Both known senders count up by one
/// per sealed packet. A redundant frame uses two, and senders keep up to 512
/// packets to resend, so a late original can be about 1024 behind.
#[derive(Default)]
struct Window {
    /// One past the highest nonce used.
    end: u64,
    used: [u64; Window::WORDS],
}

impl Window {
    const WORDS: usize = 32;
    const SIZE: u64 = 64 * Self::WORDS as u64;

    fn is_new(&self, nonce: u64) -> bool {
        // The last value has no successor, so it is never accepted.
        nonce != u64::MAX
            && (nonce >= self.end
                || (self.end - nonce <= Self::SIZE
                    && self.used[Self::word(nonce)] & bit(nonce) == 0))
    }

    /// Only for a nonce that is new and authenticated.
    fn mark(&mut self, nonce: u64) {
        if nonce >= self.end {
            if nonce - self.end >= Self::SIZE {
                self.used = [0; Self::WORDS];
            } else {
                for skipped in self.end..nonce {
                    self.used[Self::word(skipped)] &= !bit(skipped);
                }
            }
            self.end = nonce + 1;
        }
        self.used[Self::word(nonce)] |= bit(nonce);
    }

    fn word(nonce: u64) -> usize {
        (nonce / 64) as usize % Self::WORDS
    }
}

fn bit(nonce: u64) -> u64 {
    1 << (nonce % 64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{Audio, AudioFrame, AudioSink, Config, VirtualClock};
    use cidermill_airplay::audio::rtp::{HEADER_LEN, PacketSealer};
    use std::time::Duration;

    // Sealed by doubletake 3c768321's Go sender with a synthetic key, bytes
    // 0..32. The frames are 0x8c then 7, 8 or 9 bytes of 1, 2 or 3.
    const FIRST: &str =
        "80e0fffe000001e00000000094b94330ace7a7d08102b5751d9bd3fb3093417aee99d41c0000000000000000";
    const SECOND: &str = "8060ffff000003c0000000001355f15db728ad1a2b9da030c5c3985eabe2b0b4dd3f93eb290100000000000000";
    /// Repeats the first two, then adds the third.
    const THIRD: &str = "80610000000005a000000000e00f0008e00780096025a2ff54e6ebad6f474d3d72cecc63b7c61caf2887b04ce2bea42271a1ccbc68f06a031bc487d3d66c66760200000000000000";
    /// The third alone, as that sender keeps it for resending.
    const THIRD_ALONE: &str = "80600000000005a000000000db7077792c6f8bb49d240ea691dac317ebdd1a850539a279d0360300000000000000";

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn key() -> [u8; 32] {
        std::array::from_fn(|i| i as u8)
    }

    fn stream() -> SealedAudio {
        SealedAudio::new(&[key()])
    }

    fn encoded(n: u8) -> Vec<u8> {
        let mut frame = vec![n; 7 + usize::from(n)];
        frame[0] = 0x8c;
        frame
    }

    fn header(kind: u8, sequence: u16, timestamp: u32) -> [u8; HEADER_LEN] {
        let mut out = [0; HEADER_LEN];
        out[..2].copy_from_slice(&[0x80, kind]);
        out[2..4].copy_from_slice(&sequence.to_be_bytes());
        out[4..8].copy_from_slice(&timestamp.to_be_bytes());
        out
    }

    /// Sealed by cidermill-airplay's sender.
    fn sealed(nonce: u64, sequence: u16, payload: &[u8]) -> Vec<u8> {
        let header = header(PRIMARY, sequence, u32::from(sequence) * 480);
        PacketSealer::with_counter(&key(), nonce)
            .seal(&header, payload)
            .unwrap()
    }

    fn summary(frames: &[Frame]) -> Vec<(u16, u32, Vec<u8>)> {
        frames
            .iter()
            .map(|f| (f.sequence, f.timestamp, f.payload.clone()))
            .collect()
    }

    #[test]
    fn opens_packets_from_two_independent_senders() {
        let mut audio = stream();
        let frames = audio.open(&unhex(FIRST)).unwrap();
        assert_eq!(summary(&frames), [(65534, 480, encoded(1))]);
        let frames = audio.open(&unhex(SECOND)).unwrap();
        assert_eq!(summary(&frames), [(65535, 960, encoded(2))]);

        let frames = stream().open(&sealed(0, 7, b"frame")).unwrap();
        assert_eq!(summary(&frames), [(7, 3360, b"frame".to_vec())]);
    }

    #[test]
    fn redundant_frames_fill_gaps_and_repeats_are_dropped() {
        let all = [
            (65534, 480, encoded(1)),
            (65535, 960, encoded(2)),
            (0, 1440, encoded(3)),
        ];
        assert_eq!(summary(&stream().open(&unhex(THIRD)).unwrap()), all);

        let mut audio = stream();
        audio.open(&unhex(FIRST)).unwrap();
        assert_eq!(summary(&audio.open(&unhex(THIRD)).unwrap()), all[1..]);
        let resent = [&[0x80, 0xd6, 0, 0][..], &unhex(THIRD_ALONE)].concat();
        assert!(audio.open_resent(&resent).unwrap().is_empty());
        assert!(audio.open(&unhex(SECOND)).unwrap().is_empty());
    }

    #[test]
    fn a_resent_packet_opens_only_in_its_wrapper() {
        let resent = [&[0x80, 0xd6, 0, 0][..], &unhex(THIRD_ALONE)].concat();
        assert_eq!(stream().open(&resent).err(), Some(Error::Header));
        let frames = stream().open_resent(&resent).unwrap();
        assert_eq!(summary(&frames), [(0, 1440, encoded(3))]);
        let bare = unhex(THIRD_ALONE);
        assert_eq!(stream().open_resent(&bare).err(), Some(Error::Header));
        assert_eq!(stream().open_resent(&[0x80]).err(), Some(Error::Truncated));
    }

    #[test]
    fn a_wrong_key_or_changed_byte_fails_without_ending_the_stream() {
        let mut other = SealedAudio::new(&[[9; 32]]);
        assert_eq!(
            other.open(&unhex(FIRST)).err(),
            Some(Error::Unauthenticated)
        );

        let mut audio = stream();
        let good = unhex(FIRST);
        // Timestamp, SSRC, ciphertext, tag. A changed nonce fails the same way.
        for at in [4, 11, 12, good.len() - 9, good.len() - 8] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert_eq!(audio.open(&bad).err(), Some(Error::Unauthenticated), "{at}");
        }
        assert_eq!(audio.open(&good).unwrap().len(), 1);
    }

    #[test]
    fn a_replay_is_refused_even_with_a_new_sequence_number() {
        let mut audio = stream();
        let mut packet = unhex(FIRST);
        audio.open(&packet).unwrap();
        assert_eq!(audio.open(&packet).err(), Some(Error::Replayed));
        packet[3] ^= 1;
        assert_eq!(audio.open(&packet).err(), Some(Error::Replayed));
    }

    #[test]
    fn late_packets_open_until_they_leave_the_nonce_window() {
        let mut audio = stream();
        let newest = Window::SIZE + 9;
        audio.open(&sealed(newest, 100, b"new")).unwrap();
        assert_eq!(audio.open(&sealed(10, 1, b"late")).unwrap().len(), 1);
        for used in [10, 9, newest] {
            let again = sealed(used, 2, b"again");
            assert_eq!(audio.open(&again).err(), Some(Error::Replayed), "{used}");
        }
        // Moving on must not leave old marks on the reused bits.
        audio.open(&sealed(newest + 5, 101, b"n")).unwrap();
        for unused in newest + 1..newest + 5 {
            let packet = sealed(unused, unused as u16, b"x");
            assert_eq!(audio.open(&packet).unwrap().len(), 1, "{unused}");
        }
        audio.open(&sealed(newest * 9, 102, b"far")).unwrap();
        assert!(audio.open(&sealed(newest * 9 - 1, 103, b"x")).is_ok());
        let last = sealed(u64::MAX, 104, b"last");
        assert_eq!(audio.open(&last).err(), Some(Error::Replayed));
    }

    #[test]
    fn every_truncation_and_an_oversized_datagram_are_errors() {
        for packet in [unhex(FIRST), unhex(THIRD)] {
            for len in 0..packet.len() {
                assert!(stream().open(&packet[..len]).is_err(), "{len}");
            }
        }
        let large = vec![0x80; DATAGRAM_LIMIT + 1];
        assert_eq!(stream().open(&large).err(), Some(Error::TooLarge));
        assert_eq!(stream().open(&sealed(0, 1, b"")).err(), Some(Error::Format));
    }

    #[test]
    fn redundancy_headers_are_bounded_and_must_fit_the_contents() {
        let block = [0xe0, 0x07, 0x80, 0x09];
        let with = |blocks: &[u8]| {
            let mut packet = header(REDUNDANT, 5, 9600).to_vec();
            packet.extend_from_slice(blocks);
            packet.push(PRIMARY);
            packet.extend_from_slice(&[0; 64]);
            packet
        };
        let headers = |blocks: &[u8]| stream().open(&with(blocks)).err();
        // Within bounds, so it gets as far as the cipher.
        assert_eq!(
            headers(&block.repeat(HISTORY_LIMIT)),
            Some(Error::Unauthenticated)
        );
        assert_eq!(
            headers(&block.repeat(HISTORY_LIMIT + 1)),
            Some(Error::Header)
        );
        assert_eq!(headers(&[0xe0, 0, 0, 9]), Some(Error::Header));
        assert_eq!(headers(&[0xe0, 7, 0x80, 0]), Some(Error::Header));
        assert_eq!(headers(&[0xe1, 7, 0x80, 9]), Some(Error::Header));

        // These lengths are not authenticated. After the first frame's 8 bytes,
        // 19 leaves none for the current frame and 1023 is more than remain.
        for second in [[0x80, 19], [0x83, 0xff]] {
            let mut packet = unhex(THIRD);
            packet[18..20].copy_from_slice(&second);
            assert_eq!(stream().open(&packet).err(), Some(Error::Format));
        }
    }

    #[derive(Default)]
    struct Played(Vec<(u16, Duration)>);

    impl AudioSink for Played {
        fn write(&mut self, frame: AudioFrame) {
            self.0.push((frame.sequence, frame.playout));
        }
    }

    #[test]
    fn reordered_and_lost_packets_reach_the_jitter_buffer_in_order() {
        let clock = VirtualClock::default();
        let config = Config {
            clock_rate: 48_000,
            max_packets: 64,
            max_bytes: 64 * 1024,
            max_wait: Duration::from_millis(40),
        };
        let mut queue = Audio::new(&clock, Played::default(), config).unwrap();
        let mut audio = stream();
        // The second packet arrives last, after a redundant copy replaced it.
        for text in [FIRST, THIRD, SECOND] {
            for frame in audio.open(&unhex(text)).unwrap() {
                queue.push(queue.generation(), frame.rtp()).unwrap();
            }
        }
        let ms = Duration::from_millis;
        assert_eq!(
            queue.sink().0,
            [(65534, ms(0)), (65535, ms(10)), (0, ms(20))]
        );
        assert_eq!((queue.stats().lost, queue.stats().late), (0, 0));
    }
}
