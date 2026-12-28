//! Convert the mirror's four-byte Annex B stream into timed MP4 samples.
//! Accept progressive 4:2:0 baseline/main/high without custom scaling lists.
use super::{Audio, Codec, Error, Format, Recorder, Video};

pub(super) fn units(mut bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        let n = bytes
            .get(4..)
            .and_then(|b| b.windows(4).position(|w| w == [0, 0, 0, 1]))
            .map_or(bytes.len(), |i| i + 4);
        let (unit, rest) = bytes.split_at(n);
        bytes = rest;
        Some(unit)
    })
}

pub(super) struct Capture {
    pub recorder: Recorder,
    generation: u64,
    sps: Vec<u8>,
    pps: Vec<u8>,
    dirty: bool,
    previous: Option<(u32, bool, Vec<u8>)>,
    duration: u32,
    cookie: Option<[u8; 24]>,
}
impl Capture {
    pub fn new(recorder: Recorder, generation: u64) -> Self {
        Self {
            recorder,
            generation,
            sps: vec![],
            pps: vec![],
            dirty: false,
            previous: None,
            duration: 3000,
            cookie: None,
        }
    }
    pub fn video(&mut self, time: u32, bytes: &[u8]) -> Result<(), Error> {
        let mut sample = Vec::with_capacity(bytes.len());
        let mut key = false;
        let mut picture = false;
        for unit in units(bytes) {
            let nal = unit
                .get(4..)
                .filter(|n| !n.is_empty())
                .ok_or(Error::Invalid)?;
            let ty = nal[0] & 31;
            if matches!(ty, 7 | 8) {
                if nal.len() > 32760 {
                    return Err(Error::Limit);
                }
                let old = if ty == 7 {
                    &mut self.sps
                } else {
                    &mut self.pps
                };
                if old != nal {
                    *old = nal.to_vec();
                    self.dirty = true
                }
                continue;
            }
            key |= ty == 5;
            picture |= matches!(ty, 1 | 5);
            sample.extend((nal.len() as u32).to_be_bytes());
            sample.extend(nal);
        }
        if !picture {
            return Ok(());
        }
        if self.dirty || self.previous.is_none() {
            if !key || self.sps.is_empty() || self.pps.is_empty() {
                return Ok(());
            }
            self.flush_picture(None)?;
            let (width, height) = dimensions(&self.sps).ok_or(Error::Invalid)?;
            let mut config = vec![1, self.sps[1], self.sps[2], self.sps[3], 255, 225];
            config.extend((self.sps.len() as u16).to_be_bytes());
            config.extend(&self.sps);
            config.push(1);
            config.extend((self.pps.len() as u16).to_be_bytes());
            config.extend(&self.pps);
            self.recorder.configure(
                self.generation,
                Format {
                    video: Some(Video {
                        codec: Codec::H264,
                        width,
                        height,
                        config: &config,
                    }),
                    audio: Some(Audio::Eld),
                },
            )?;
            self.dirty = false;
        } else {
            self.flush_picture(Some(time))?
        }
        self.previous = Some((time, key, sample));
        Ok(())
    }
    fn flush_picture(&mut self, next: Option<u32>) -> Result<(), Error> {
        if let Some((time, key, sample)) = self.previous.take() {
            if let Some(next) = next {
                self.duration = next.wrapping_sub(time)
            }
            self.recorder
                .video(self.generation, self.duration, key, &sample)?
        }
        Ok(())
    }
    pub fn eld(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.previous.is_some() {
            self.recorder.audio(self.generation, 480, bytes)?
        }
        Ok(())
    }
    pub fn alac(&mut self, cookie: [u8; 24], duration: u32, bytes: &[u8]) -> Result<(), Error> {
        if self.cookie != Some(cookie) {
            self.recorder.configure(
                self.generation,
                Format {
                    video: None,
                    audio: Some(Audio::Alac(&cookie)),
                },
            )?;
            self.cookie = Some(cookie)
        }
        self.recorder.audio(self.generation, duration, bytes)
    }
    pub fn finish(mut self) -> Result<(), Error> {
        self.flush_picture(None)?;
        self.recorder.finish()
    }
}

struct Bits {
    data: Vec<u8>,
    at: usize,
}
impl Bits {
    fn bit(&mut self) -> Option<u32> {
        let b = self.data.get(self.at / 8)? >> (7 - self.at % 8);
        self.at += 1;
        Some(u32::from(b & 1))
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 16 {
                return None;
            }
        }
        let mut n = 1;
        for _ in 0..zeros {
            n = n * 2 + self.bit()?
        }
        Some(n - 1)
    }
}
fn dimensions(sps: &[u8]) -> Option<(u16, u16)> {
    let mut bits = Bits {
        data: Vec::new(),
        at: 0,
    };
    let mut zeros = 0;
    for &b in sps.get(4..)? {
        if zeros == 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        bits.data.push(b)
    }
    bits.ue()?;
    match sps[1] {
        66 | 77 | 88 => (),
        100 => {
            if bits.ue()? != 1
                || bits.ue()? != 0
                || bits.ue()? != 0
                || bits.bit()? != 0
                || bits.bit()? != 0
            {
                return None;
            }
        }
        _ => return None,
    }
    bits.ue()?;
    match bits.ue()? {
        0 => {
            bits.ue()?;
        }
        1 => {
            bits.bit()?;
            bits.ue()?;
            bits.ue()?;
            let count = bits.ue()?;
            if count > 255 {
                return None;
            }
            for _ in 0..count {
                bits.ue()?;
            }
        }
        2 => (),
        _ => return None,
    }
    bits.ue()?;
    bits.bit()?;
    let mut width = (bits.ue()? + 1) * 16;
    let mut height = (bits.ue()? + 1) * 16;
    if bits.bit()? != 1 {
        return None;
    }
    bits.bit()?;
    if bits.bit()? != 0 {
        width = width.checked_sub(2 * (bits.ue()? + bits.ue()?))?;
        height = height.checked_sub(2 * (bits.ue()? + bits.ue()?))?
    }
    Some((width.try_into().ok()?, height.try_into().ok()?))
}
