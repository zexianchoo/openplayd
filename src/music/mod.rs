//! Standalone, realtime Apple Lossless. No picture clock or mirrored audio.

mod output;
mod playout;
mod session;
pub use output::{Encoded, OpenSink, Output, Parameter, Pcm, Reply, Sink};
pub(crate) use session::{Session, Stage};

use crate::media::{eld::contain, sealed_audio::DATAGRAM_LIMIT};
use cidermill_airplay::{
    audio::StreamFormat,
    receiver::{AudioStreamFormat, PacketDecoder},
};
use std::io;

/// One supported realtime stream profile. Do not infer support from a codec ID alone.
pub const FORMAT: StreamFormat = StreamFormat::ALAC_44100_16_STEREO;
const PCM_BYTES: usize = FORMAT.frames_per_packet as usize * 4;

/// Decodes one bounded 352-sample stereo access unit at a time. No container or I/O.
pub struct Alac(PacketDecoder);

impl Alac {
    pub fn new() -> io::Result<Self> {
        let format = AudioStreamFormat::new(
            FORMAT.compression,
            FORMAT.audio_format,
            FORMAT.sample_rate,
            FORMAT.frames_per_packet,
        );
        PacketDecoder::new(format)
            .map(Self)
            .map_err(|_| io::ErrorKind::Unsupported.into())
    }

    /// Interleaved signed 16-bit little-endian, exactly 44.1 kHz. An invalid
    /// frame never leaves a partially updated decoder for the next packet.
    pub fn decode(&mut self, frame: &[u8]) -> io::Result<[u8; PCM_BYTES]> {
        if frame.is_empty() || frame.len() > DATAGRAM_LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // PacketDecoder also checks predictor hazards. Its inner catch_unwind
        // does not silence panic diagnostics, so use the same guard as AAC-ELD.
        let decoded = contain(|| self.0.decode(frame)).and_then(Result::ok);
        let Some(samples) = decoded.filter(|samples| samples.len() == PCM_BYTES / 2) else {
            *self = Self::new()?;
            return Err(io::ErrorKind::InvalidData.into());
        };
        let mut pcm = [0; PCM_BYTES];
        for (out, sample) in pcm.as_chunks_mut().0.iter_mut().zip(samples) {
            *out = sample.to_le_bytes();
        }
        Ok(pcm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RAMP: &[u8] = include_bytes!("../../tests/fixtures/music/ramp.alac");

    #[test]
    fn independently_compressed_channels_are_exact() {
        let mut decoder = Alac::new().unwrap();
        let expected: Vec<_> = (0..352_i32)
            .flat_map(|i| [i * 151 - 30000, 31000 - i * 173])
            .flat_map(|sample| (sample as i16).to_le_bytes())
            .collect();
        assert_eq!(decoder.decode(RAMP).unwrap().as_slice(), expected);
        for invalid in [&[][..], &RAMP[..10], &[0; 2049], &[255; 19]] {
            assert!(decoder.decode(invalid).is_err());
        }
        assert_eq!(decoder.decode(RAMP).unwrap().as_slice(), expected);
    }
}
