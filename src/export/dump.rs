use super::{
    Error, Limits, MAX_UNIT, Source,
    files::{Destination, Pending},
};
use std::path::Path;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Aac,
    Alac,
    Unknown,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DumpKind {
    Audio,
    H264,
}
/// One route. Retain whole packets/NALs only. Drop without finish cancels.
pub struct Dump {
    source: Source,
    dest: Destination,
    kind: DumpKind,
    count: Option<u32>,
    written: u32,
    encoding: Option<Encoding>,
    current: Option<Pending>,
    stopped: bool,
}
impl Dump {
    pub fn new(
        source: Source,
        path: &Path,
        base: &str,
        kind: DumpKind,
        count: Option<u32>,
        limits: Limits,
    ) -> Result<Self, Error> {
        source.generation()?;
        if count == Some(0) || kind == DumpKind::H264 && !matches!(source, Source::OwnedMirror(_)) {
            return Err(Error::Invalid);
        }
        Ok(Self::start(
            source,
            Destination::new(path, base, limits)?,
            kind,
            count,
        ))
    }
    pub(super) fn start(
        source: Source,
        dest: Destination,
        kind: DumpKind,
        count: Option<u32>,
    ) -> Self {
        Self {
            source,
            dest,
            kind,
            count,
            written: 0,
            encoding: None,
            current: None,
            stopped: false,
        }
    }
    /// One ordered encoded audio packet. No RTP or file framing is added.
    pub fn packet(
        &mut self,
        generation: u64,
        encoding: Encoding,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.source.check(generation)?;
        if self.kind != DumpKind::Audio {
            return Err(Error::Invalid);
        }
        let rotate = self.encoding != Some(encoding);
        self.encoding = Some(encoding);
        self.unit(
            match encoding {
                Encoding::Aac => "aac",
                Encoding::Alac => "alac",
                Encoding::Unknown => "aud",
            },
            rotate,
            bytes,
        )
    }
    /// A single Annex B NAL, including its start code. An SPS begins the next counted group.
    pub fn nal(&mut self, generation: u64, bytes: &[u8]) -> Result<(), Error> {
        self.source.check(generation)?;
        let payload = bytes
            .strip_prefix(&[0, 0, 0, 1])
            .or_else(|| bytes.strip_prefix(&[0, 0, 1]))
            .ok_or(Error::Invalid)?;
        if self.kind != DumpKind::H264 || payload.is_empty() || payload[0] & 0x80 != 0 {
            return Err(Error::Invalid);
        }
        self.unit("h264", self.count.is_some() && payload[0] & 31 == 7, bytes)
    }
    fn unit(&mut self, suffix: &str, rotate: bool, bytes: &[u8]) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        self.stopped = true;
        let mut current = self.current.take();
        if rotate {
            if let Some(old) = current.take() {
                old.publish()?
            }
            self.written = 0;
        }
        if bytes.is_empty() || bytes.len() > MAX_UNIT {
            return Err(Error::Limit);
        }
        if self.count.is_none_or(|n| self.written < n) {
            let mut file = match current.take() {
                Some(file) => file,
                None => self
                    .dest
                    .create(suffix, self.kind == DumpKind::Audio || self.count.is_some())?,
            };
            file.append(bytes, &mut self.dest.budget)?;
            self.written += 1;
            current = Some(file);
        }
        self.current = current;
        self.stopped = false;
        Ok(())
    }
    pub fn finish(self) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        if let Some(file) = self.current {
            file.publish()?
        }
        Ok(())
    }
}
