//! Non-fragmented ISO BMFF. One access unit per chunk, no B-frame reordering.
//! Only indexes stay in memory. An unfinished movie is never published.
use super::{
    Error, Limits, MAX_UNIT, Source,
    files::{Destination, Pending},
};
use std::{
    io::{Seek, SeekFrom, Write},
    path::Path,
};
const MAX_SAMPLES: usize = 250_000;
const AUDIO_RATE: u32 = 44100;
const VIDEO_RATE: u32 = 90000;
#[derive(Clone, Copy)]
pub enum Codec {
    H264,
    H265,
}
/// Decoder configuration record without the avcC/hvcC box header.
#[derive(Clone, Copy)]
pub struct Video<'a> {
    pub codec: Codec,
    pub width: u16,
    pub height: u16,
    pub config: &'a [u8],
}
/// 44.1 kHz stereo. ALAC takes the 24-byte codec cookie, AAC means LC.
#[derive(Clone, Copy)]
pub enum Audio<'a> {
    Alac(&'a [u8; 24]),
    Aac,
    Eld,
}
#[derive(Clone, Copy)]
pub struct Format<'a> {
    pub video: Option<Video<'a>>,
    pub audio: Option<Audio<'a>>,
}

pub struct Recorder {
    source: Source,
    dest: Destination,
    current: Option<Movie>,
    failed: bool,
}
struct Movie {
    out: Pending,
    video: Option<Track>,
    audio: Option<Track>,
}
struct Track {
    entry: Vec<u8>,
    width: u16,
    height: u16,
    clock: u32,
    duration: u32,
    samples: Vec<Sample>,
}
struct Sample {
    offset: u32,
    size: u32,
    ticks: u32,
    key: bool,
}
impl Recorder {
    pub fn new(source: Source, path: &Path, base: &str, limits: Limits) -> Result<Self, Error> {
        source.generation()?;
        Ok(Self::start(source, Destination::new(path, base, limits)?))
    }
    pub(super) fn start(source: Source, dest: Destination) -> Self {
        Self {
            source,
            dest,
            current: None,
            failed: false,
        }
    }
    /// Start a new format epoch. A prior completed epoch survives subsequent errors.
    pub fn configure(&mut self, generation: u64, format: Format<'_>) -> Result<(), Error> {
        self.source.check(generation)?;
        if self.failed {
            return Err(Error::Stopped);
        }
        self.failed = true;
        self.flush()?;
        let suffix = match (self.source, format.video, format.audio) {
            (Source::OwnedMirror(_), Some(v), _) => match v.codec {
                Codec::H264 => "h264.mp4",
                Codec::H265 => "h265.mp4",
            },
            (Source::OwnedAudio(_), None, Some(Audio::Alac(_))) => "alac.mp4",
            (Source::OwnedAudio(_), None, Some(_)) => "aac.mp4",
            _ => return Err(Error::Invalid),
        };
        let video = format.video.map(Track::video).transpose()?;
        let audio = format.audio.map(Track::audio).transpose()?;
        let mut out = self.dest.create(suffix, true)?;
        out.append(
            &atom(b"ftyp", b"isom\0\0\x02\0isomiso2mp41"),
            &mut self.dest.budget,
        )?;
        out.append(b"\0\0\0\0mdat", &mut self.dest.budget)?;
        self.current = Some(Movie { out, video, audio });
        self.failed = false;
        Ok(())
    }
    /// One length-prefixed coded picture in decode/display order, duration in 90 kHz ticks.
    pub fn video(
        &mut self,
        generation: u64,
        ticks: u32,
        key: bool,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.sample(generation, true, ticks, key, bytes)
    }
    /// One raw coded packet, duration in samples per channel.
    pub fn audio(&mut self, generation: u64, ticks: u32, bytes: &[u8]) -> Result<(), Error> {
        self.sample(generation, false, ticks, true, bytes)
    }
    fn sample(
        &mut self,
        g: u64,
        video: bool,
        ticks: u32,
        key: bool,
        data: &[u8],
    ) -> Result<(), Error> {
        self.source.check(g)?;
        if self.failed {
            return Err(Error::Stopped);
        }
        self.failed = true;
        let mut m = self.current.take().ok_or(Error::Invalid)?;
        let t = if video { &mut m.video } else { &mut m.audio }
            .as_mut()
            .ok_or(Error::Invalid)?;
        if ticks == 0 || ticks > t.clock * 10 || data.is_empty() || (!key && t.samples.is_empty()) {
            return Err(Error::Invalid);
        }
        if t.samples.len() >= MAX_SAMPLES || data.len() > MAX_UNIT {
            return Err(Error::Limit);
        }
        if video {
            let mut left = data;
            while !left.is_empty() {
                let (len, tail) = left.split_first_chunk::<4>().ok_or(Error::Invalid)?;
                let n = u32::from_be_bytes(*len) as usize;
                if n == 0 {
                    return Err(Error::Invalid);
                }
                left = tail.get(n..).ok_or(Error::Invalid)?;
            }
        }
        t.duration = t.duration.checked_add(ticks).ok_or(Error::Limit)?;
        t.samples.push(Sample {
            offset: m.out.len,
            size: data.len() as u32,
            ticks,
            key,
        });
        m.out.append(data, &mut self.dest.budget)?;
        self.current = Some(m);
        self.failed = false;
        Ok(())
    }
    fn flush(&mut self) -> Result<(), Error> {
        let Some(mut m) = self.current.take() else {
            return Ok(());
        };
        if m.video.as_ref().is_some_and(|v| v.samples.is_empty()) {
            return Err(Error::Invalid);
        }
        let tracks: Vec<_> = m
            .video
            .iter()
            .chain(m.audio.iter())
            .filter(|t| !t.samples.is_empty())
            .collect();
        if tracks.is_empty() {
            return Err(Error::Invalid);
        }
        let mut header = words(&[
            0,
            0,
            0,
            1000,
            tracks.iter().map(|t| t.ms()).max().unwrap_or(0),
            65536,
            0x01000000,
            0,
            0,
        ]);
        header.extend(matrix());
        header.extend(words(&[0, 0, 0, 0, 0, 0, tracks.len() as u32 + 1]));
        let mut moov = atom(b"mvhd", &header);
        for (i, t) in tracks.iter().enumerate() {
            moov.extend(t.trak(i as u32 + 1))
        }
        let mdat_size = m.out.len - 28;
        m.out.append(&atom(b"moov", &moov), &mut self.dest.budget)?;
        m.out.file.seek(SeekFrom::Start(28))?;
        m.out.file.write_all(&mdat_size.to_be_bytes())?;
        m.out.publish()
    }
    pub fn finish(mut self) -> Result<(), Error> {
        if self.failed {
            return Err(Error::Stopped);
        }
        self.flush()
    }
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}
fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}
fn matrix() -> Vec<u8> {
    words(&[65536, 0, 0, 0, 65536, 0, 0, 0, 1 << 30])
}
impl Track {
    fn video(v: Video<'_>) -> Result<Self, Error> {
        let (kind, config, minimum) = match v.codec {
            Codec::H264 => (b"avc1", b"avcC", 7),
            Codec::H265 => (b"hvc1", b"hvcC", 23),
        };
        if !(1..=8192).contains(&v.width)
            || !(1..=8192).contains(&v.height)
            || !(minimum..=65535).contains(&v.config.len())
            || v.config[0] != 1
        {
            return Err(Error::Invalid);
        }
        let mut body = words(&[
            0,
            1,
            0,
            0,
            0,
            0,
            u32::from(v.width) << 16 | u32::from(v.height),
            72 << 16,
            72 << 16,
            0,
        ]);
        body.extend([0, 1]);
        body.extend([0; 32]);
        body.extend([0, 24, 255, 255]);
        body.extend(atom(config, v.config));
        Ok(Self {
            entry: atom(kind, &body),
            width: v.width,
            height: v.height,
            clock: VIDEO_RATE,
            duration: 0,
            samples: vec![],
        })
    }
    fn audio(a: Audio<'_>) -> Result<Self, Error> {
        let mut body = words(&[0, 1, 0, 0, 0x20010, 0, AUDIO_RATE << 16]);
        let kind = if let Audio::Alac(cookie) = a {
            if cookie[5] != 16 || cookie[9] != 2 || cookie[20..] != AUDIO_RATE.to_be_bytes() {
                return Err(Error::Invalid);
            }
            body.extend(atom(b"alac", &[&[0; 4][..], cookie].concat()));
            b"alac"
        } else {
            let asc: &[u8] = match a {
                Audio::Eld => &[0xf8, 0xe8, 0x50, 0],
                _ => &[0x12, 0x10],
            };
            let n = asc.len() as u8;
            // ES descriptor, MPEG-4 audio decoder descriptor, ASC and SL descriptor.
            let mut es = vec![0, 0, 0, 0, 3, 23 + n, 0, 1, 0, 4, 15 + n, 0x40, 0x15];
            es.extend([0; 11]);
            es.extend([5, n]);
            es.extend(asc);
            es.extend([6, 1, 2]);
            body.extend(atom(b"esds", &es));
            b"mp4a"
        };
        Ok(Self {
            entry: atom(kind, &body),
            width: 0,
            height: 0,
            clock: AUDIO_RATE,
            duration: 0,
            samples: vec![],
        })
    }
    fn ms(&self) -> u32 {
        (u64::from(self.duration) * 1000).div_ceil(u64::from(self.clock)) as u32
    }
    fn trak(&self, id: u32) -> Vec<u8> {
        let video = self.width != 0;
        let mut header = words(&[
            7,
            0,
            0,
            id,
            0,
            self.ms(),
            0,
            0,
            0,
            if video { 0 } else { 1 << 24 },
        ]);
        header.extend(matrix());
        header.extend(words(&[
            u32::from(self.width) << 16,
            u32::from(self.height) << 16,
        ]));
        let mut track = atom(b"tkhd", &header);
        let mut mdia = atom(
            b"mdhd",
            &words(&[0, 0, 0, self.clock, self.duration, 0x55c40000]),
        );
        let mut handler = vec![0; 8];
        handler.extend(if video { b"vide" } else { b"soun" });
        handler.extend([0; 13]);
        mdia.extend(atom(b"hdlr", &handler));
        let mut minf = if video {
            atom(b"vmhd", &words(&[1, 0, 0]))
        } else {
            atom(b"smhd", &[0; 8])
        };
        let mut refs = words(&[0, 1]);
        refs.extend(atom(b"url ", &words(&[1])));
        minf.extend(atom(b"dinf", &atom(b"dref", &refs)));
        let mut desc = words(&[0, 1]);
        desc.extend(&self.entry);
        let mut stbl = atom(b"stsd", &desc);
        let n = self.samples.len() as u32;
        let mut time = words(&[0, n]);
        let mut size = words(&[0, 0, n]);
        let mut offsets = words(&[0, n]);
        let mut keys = words(&[0, 0]);
        for (i, s) in self.samples.iter().enumerate() {
            time.extend(1u32.to_be_bytes());
            time.extend(s.ticks.to_be_bytes());
            size.extend(s.size.to_be_bytes());
            offsets.extend(s.offset.to_be_bytes());
            if video && s.key {
                keys.extend((i as u32 + 1).to_be_bytes())
            }
        }
        stbl.extend(atom(b"stts", &time));
        stbl.extend(atom(b"stsc", &words(&[0, 1, 1, 1, 1])));
        stbl.extend(atom(b"stsz", &size));
        stbl.extend(atom(b"stco", &offsets));
        if video {
            let count = keys.len() as u32 / 4 - 2;
            keys[4..8].copy_from_slice(&count.to_be_bytes());
            stbl.extend(atom(b"stss", &keys))
        }
        minf.extend(atom(b"stbl", &stbl));
        mdia.extend(atom(b"minf", &minf));
        track.extend(atom(b"mdia", &mdia));
        atom(b"trak", &track)
    }
}
