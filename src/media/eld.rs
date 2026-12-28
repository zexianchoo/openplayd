//! Decodes mirrored AAC-ELD: 480-sample stereo frames at 44.1 kHz.
//!
//! Frames come from a paired sender, but the decoder still treats them as
//! hostile: each gives one fixed-size block of samples or nothing.
use rusty_aac::{config, decode::Decoder};
use std::{
    cell::Cell,
    panic::{self, AssertUnwindSafe},
    sync::Once,
};

pub const RATE: u32 = 44_100;
pub const CHANNELS: u16 = 2;
/// Samples per channel in every frame.
pub const FRAME: usize = 480;
/// One decoded frame of interleaved signed 16-bit little-endian samples.
pub type Pcm = [u8; FRAME * CHANNELS as usize * 2];

/// AAC-ELD, 44.1 kHz, stereo, 480 samples, no SBR. UxPlay uses the same bytes.
const CONFIG: [u8; 4] = [0xf8, 0xe8, 0x50, 0x00];

pub struct EldDecoder(Decoder);

impl EldDecoder {
    pub fn new() -> Option<Self> {
        // `AacDecoder` would treat a frame that looks like ADTS as a new format.
        let config = config::parse(&CONFIG).ok()?;
        Decoder::with_stream_config(config).ok().map(Self)
    }

    /// `None` if the frame is damaged. Later frames can still be decoded.
    pub fn decode(&mut self, frame: &[u8]) -> Option<Pcm> {
        let Some(decoded) = contain(|| self.0.decode(frame, None)) else {
            // A panic can leave the decoder's state half updated.
            *self = Self::new()?;
            return None;
        };
        let decoded = decoded.ok()?;
        let mut pcm = [0; size_of::<Pcm>()];
        if (decoded.sample_rate, decoded.channels) != (RATE, CHANNELS)
            || decoded.samples.len() * 2 != pcm.len()
        {
            return None;
        }
        for (out, sample) in pcm.as_chunks_mut().0.iter_mut().zip(&decoded.samples) {
            // Damaged frames can decode to huge values or NaN, which casts to 0.
            let sample = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            *out = sample.to_le_bytes();
        }
        Some(pcm)
    }
}

thread_local!(static QUIET: Cell<bool> = const { Cell::new(false) });

/// Runs `work`, turning a panic into `None`. The message is not printed,
/// because it can contain numbers taken from the sender's audio.
pub(crate) fn contain<T>(work: impl FnOnce() -> T) -> Option<T> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let print = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !QUIET.get() {
                print(info);
            }
        }));
    });
    QUIET.set(true);
    let result = panic::catch_unwind(AssertUnwindSafe(work));
    QUIET.set(false);
    result.ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 440 Hz left and 1 kHz right, made for this test with Apple's encoder.
    pub(crate) fn tones() -> Vec<&'static [u8]> {
        let mut rest: &[u8] = include_bytes!("../../tests/eld_tones.bin");
        let mut frames = Vec::new();
        while let Some((size, tail)) = rest.split_first_chunk() {
            let (frame, tail) = tail.split_at(u16::from_be_bytes(*size).into());
            frames.push(frame);
            rest = tail;
        }
        frames
    }

    /// Share of one channel's power that is at `hertz`.
    fn share(pcm: &[Pcm], channel: usize, hertz: f64) -> f64 {
        let samples: Vec<f64> = pcm
            .iter()
            .flat_map(|frame| frame.as_chunks::<4>().0)
            .map(|both| i16::from_le_bytes([both[channel * 2], both[channel * 2 + 1]]).into())
            .collect();
        let (mut re, mut im) = (0.0, 0.0);
        for (n, sample) in samples.iter().enumerate() {
            let angle = std::f64::consts::TAU * hertz * n as f64 / f64::from(RATE);
            re += sample * angle.cos();
            im += sample * angle.sin();
        }
        let power: f64 = samples.iter().map(|s| s * s).sum();
        assert!(power > 0.0, "silent");
        2.0 * (re * re + im * im) / (power * samples.len() as f64)
    }

    #[test]
    fn decodes_a_different_tone_on_each_side() {
        let mut decoder = EldDecoder::new().unwrap();
        let pcm: Vec<Pcm> = tones().iter().filter_map(|f| decoder.decode(f)).collect();
        assert_eq!(pcm.len(), 12);
        // The first frames lack the history that the filter overlaps with.
        assert!(share(&pcm[4..], 0, 440.0) > 0.99);
        assert!(share(&pcm[4..], 1, 1000.0) > 0.99);
        assert!(share(&pcm[4..], 0, 1000.0) < 0.01);
    }

    #[test]
    fn recovers_after_damaged_frames() {
        let tones = tones();
        let mut decoder = EldDecoder::new().unwrap();
        assert!(decoder.decode(&[]).is_none());
        for frame in &tones {
            for at in 0..frame.len() {
                let _ = decoder.decode(&frame[..at]);
                let mut bad = frame.to_vec();
                bad[at] ^= 0x55;
                let _ = decoder.decode(&bad);
            }
        }
        // An ADTS header must not switch the decoder to another format.
        let _ = decoder.decode(&[0xff, 0xf1, 0x50, 0x80, 0x0c, 0x9f, 0xfc, 0, 0]);
        let pcm: Vec<Pcm> = tones.iter().filter_map(|f| decoder.decode(f)).collect();
        assert_eq!(pcm.len(), 12);
        assert!(share(&pcm[4..], 0, 440.0) > 0.99);
    }

    #[test]
    fn a_panic_is_contained() {
        assert_eq!(contain(|| -> u8 { panic!("contained") }), None);
        assert_eq!(contain(|| 7), Some(7));
        assert!(!QUIET.get());
    }
}
