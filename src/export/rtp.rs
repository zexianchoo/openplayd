//! Clear RTP only, without RTCP, transport passthrough, DNS or redirection.
use super::{Codec, Error, MAX_UNIT, Source};
use std::{
    net::{SocketAddr, UdpSocket},
    sync::atomic::{AtomicU32, Ordering},
};
const PACKET: usize = 1200;
const PAYLOAD: usize = PACKET - 12;
/// One connected, nonblocking loopback socket for a single selected stream.
pub struct Forwarder {
    source: Source,
    socket: UdpSocket,
    pt: u8,
    seq: u16,
    ssrc: u32,
    left: u32,
    kind: Option<bool>,
}
impl Forwarder {
    pub(super) fn validate(target: SocketAddr, pt: u8, bytes: u32) -> Result<(), Error> {
        if !target.ip().is_loopback()
            || target.port() == 0
            || !(96..=127).contains(&pt)
            || bytes == 0
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub fn new(source: Source, target: SocketAddr, pt: u8, bytes: u32) -> Result<Self, Error> {
        source.generation()?;
        Self::validate(target, pt, bytes)?;
        let socket = UdpSocket::bind(if target.is_ipv4() {
            "127.0.0.1:0"
        } else {
            "[::1]:0"
        })
        .map_err(|_| Error::Network)?;
        socket
            .connect(target)
            .and_then(|_| socket.set_nonblocking(true))
            .map_err(|_| Error::Network)?;
        static SSRC: AtomicU32 = AtomicU32::new(1);
        Ok(Self {
            source,
            socket,
            pt,
            seq: 0,
            ssrc: SSRC.fetch_add(1, Ordering::Relaxed),
            left: bytes,
            kind: None,
        })
    }
    fn check(&mut self, g: u64, video: bool, data: &[u8]) -> Result<(), Error> {
        self.source.check(g)?;
        if self.left == 0 {
            return Err(Error::Stopped);
        }
        if data.is_empty()
            || data.len() > MAX_UNIT
            || video && !matches!(self.source, Source::OwnedMirror(_))
            || self.kind.is_some_and(|v| v != video)
        {
            return Err(Error::Invalid);
        }
        self.kind = Some(video);
        Ok(())
    }
    fn send(&mut self, time: u32, last: bool, header: &[u8], data: &[u8]) -> Result<(), Error> {
        let n = 12 + header.len() + data.len();
        let mut packet = [0; PACKET];
        packet[0] = 128;
        packet[1] = self.pt | if last { 128 } else { 0 };
        packet[2..4].copy_from_slice(&self.seq.to_be_bytes());
        packet[4..8].copy_from_slice(&time.to_be_bytes());
        packet[8..12].copy_from_slice(&self.ssrc.to_be_bytes());
        packet[12..12 + header.len()].copy_from_slice(header);
        packet[12 + header.len()..n].copy_from_slice(data);
        let budget = std::mem::take(&mut self.left);
        let left = budget.checked_sub(n as u32).ok_or(Error::Limit)?;
        if self.socket.send(&packet[..n]).ok() != Some(n) {
            return Err(Error::Network);
        }
        self.left = left;
        self.seq = self.seq.wrapping_add(1);
        Ok(())
    }
    /// Interleaved 44.1 kHz stereo S16LE to network-order L16. Timestamp in sample pairs.
    pub fn pcm(&mut self, g: u64, mut time: u32, bytes: &[u8]) -> Result<(), Error> {
        self.check(g, false, bytes)?;
        if !bytes.len().is_multiple_of(4) {
            return Err(Error::Invalid);
        }
        for part in bytes.chunks(PAYLOAD) {
            let mut out = [0; PAYLOAD];
            out[..part.len()].copy_from_slice(part);
            for word in out[..part.len()].as_chunks_mut::<2>().0 {
                word.swap(0, 1)
            }
            self.send(time, false, &[], &out[..part.len()])?;
            time = time.wrapping_add((part.len() / 4) as u32)
        }
        Ok(())
    }
    /// One NAL without Annex B prefix. Timestamp at 90 kHz, marker on the last NAL of each picture.
    pub fn nal(
        &mut self,
        g: u64,
        codec: Codec,
        time: u32,
        last: bool,
        nal: &[u8],
    ) -> Result<(), Error> {
        self.check(g, true, nal)?;
        let first = nal[0];
        let (skip, mut header, ty) = match codec {
            Codec::H264 if (1..=23).contains(&(first & 31)) => {
                (1, [first & 0xe0 | 28, 0, 0], first & 31)
            }
            Codec::H265 if nal.len() >= 2 && nal[1] & 7 != 0 && (first >> 1) & 63 < 48 => {
                (2, [first & 0x81 | 98, nal[1], 0], (first >> 1) & 63)
            }
            _ => return Err(Error::Invalid),
        };
        if first & 128 != 0 {
            return Err(Error::Invalid);
        }
        if nal.len() <= PAYLOAD {
            return self.send(time, last, &[], nal);
        }
        let parts = nal[skip..].chunks(PAYLOAD - skip - 1);
        let count = parts.len();
        for (i, part) in parts.enumerate() {
            let end = i + 1 == count;
            header[skip] = ty | if i == 0 { 128 } else { 0 } | if end { 64 } else { 0 };
            self.send(time, last && end, &header[..=skip], part)?
        }
        Ok(())
    }
}
