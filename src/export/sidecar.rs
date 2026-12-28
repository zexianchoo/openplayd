//! Current-session files only. No fetches and no remote control actions.
use super::{
    Error, Limits, Source,
    files::{self, Pending},
};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};

pub enum Dacp {
    File(String),
    Home,
}
/// Already decoded and validated by the authorized M10 artwork pipeline.
/// Keep the original compressed bytes, never a URL or the decoded pixels.
#[derive(Clone, Copy)]
pub struct Cover<'a> {
    pub width: u32,
    pub height: u32,
    pub encoded: &'a [u8],
}
#[derive(Default)]
pub struct Track<'a> {
    pub title: Option<&'a str>,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub cover: Option<Cover<'a>>,
}

#[derive(Clone)]
struct Slot {
    dir: Arc<File>,
    leaf: String,
    limits: Limits,
}
impl Slot {
    fn new(path: &Path, leaf: &str, limits: Limits) -> Result<Self, Error> {
        files::name(leaf)?;
        Ok(Self {
            dir: files::directory(path)?,
            leaf: leaf.into(),
            limits,
        })
    }
    fn open(&self) -> FileState {
        FileState {
            slot: self.clone(),
            current: None,
        }
    }
}
struct FileState {
    slot: Slot,
    current: Option<Pending>,
}
impl FileState {
    fn expire(&mut self) -> Result<(), Error> {
        if let Some(old) = &self.current {
            old.expire()?;
            self.current = None
        }
        Ok(())
    }
    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        self.slot.limits.files = self.slot.limits.files.checked_sub(1).ok_or(Error::Limit)?;
        let mut staged = Pending::new(self.slot.dir.clone(), self.slot.leaf.clone())?;
        staged.append(data, &mut self.slot.limits)?;
        self.current = Some(staged.replace(self.current.as_ref())?);
        Ok(())
    }
    fn update(&mut self, data: Result<Option<&[u8]>, Error>) -> Result<(), Error> {
        let result = match data {
            Ok(Some(data)) => self.write(data),
            Ok(None) => return self.expire(),
            Err(e) => Err(e),
        };
        if result.is_err() {
            self.expire()?
        }
        result
    }
}
impl Drop for FileState {
    fn drop(&mut self) {
        let _ = self.expire();
    }
}

/// Only named selections exist. Each has an independent byte and replacement budget.
pub struct Snapshots {
    art: Option<Slot>,
    text: Option<Slot>,
    control: Option<Slot>,
}
impl Snapshots {
    pub fn new(
        dir: &Path,
        art: Option<&str>,
        text: Option<&str>,
        control: Option<Dacp>,
        limits: Limits,
    ) -> Result<Self, Error> {
        limits.validate()?;
        if art.is_some() && art == text {
            return Err(Error::Invalid);
        }
        let slot = |name: &str| Slot::new(dir, name, limits);
        let control = match control {
            Some(Dacp::File(file)) => {
                if [art, text].contains(&Some(file.as_str())) {
                    return Err(Error::Invalid);
                }
                Some(slot(&file)?)
            }
            Some(Dacp::Home) => {
                let home = PathBuf::from(std::env::var_os("HOME").ok_or(Error::Invalid)?);
                if !home.is_absolute() {
                    return Err(Error::Invalid);
                }
                Some(Slot {
                    dir: files::directory(&home)?,
                    leaf: ".uxplay.dacp".into(),
                    limits,
                })
            }
            None => None,
        };
        Ok(Self {
            art: art.map(slot).transpose()?,
            text: text.map(slot).transpose()?,
            control,
        })
    }
    pub fn start(&self, source: Source) -> Result<Current, Error> {
        source.generation()?;
        let music = matches!(source, Source::OwnedAudio(_));
        Ok(Current {
            source,
            order: None,
            art: self.art.as_ref().filter(|_| music).map(Slot::open),
            text: self.text.as_ref().filter(|_| music).map(Slot::open),
            control: self.control.as_ref().map(Slot::open),
        })
    }
}
/// Nonblocking M10 sink bridge: one in-flight and one pending full update.
/// Newer pending updates replace older ones. No file I/O under the mailbox lock.
pub struct TrackWriter {
    tx: Option<SyncSender<()>>,
    pending: Arc<Mutex<Option<Update>>>,
    art: bool,
    text: bool,
    join: Option<JoinHandle<Result<(), Error>>>,
}
struct Update {
    text: Option<String>,
    image: Option<Vec<u8>>,
}
impl Snapshots {
    pub fn writer(&self, source: Source) -> Result<TrackWriter, Error> {
        if !matches!(source, Source::OwnedAudio(_)) {
            return Err(Error::Excluded);
        }
        let mut current = self.start(source)?;
        let (tx, rx) = mpsc::sync_channel(1);
        let pending = Arc::new(Mutex::new(None::<Update>));
        let slot = pending.clone();
        let join = thread::Builder::new().spawn(move || {
            let mut result = Ok(());
            for () in rx {
                let update = slot.lock().map_err(|_| Error::Stopped)?.take();
                let Some(update) = update else { continue };
                if let Some(file) = current.art.as_mut() {
                    result = result.and(file.update(Ok(update.image.as_deref())))
                }
                if let Some(file) = current.text.as_mut() {
                    result = result.and(file.update(Ok(update.text.as_deref().map(str::as_bytes))))
                }
            }
            current.finish().and(result)
        })?;
        Ok(TrackWriter {
            tx: Some(tx),
            join: Some(join),
            pending,
            art: self.art.is_some(),
            text: self.text.is_some(),
        })
    }
}
impl TrackWriter {
    /// Supply complete snapshots in M10 presentation order. Clear with Track::default().
    pub fn present(&mut self, track: Track<'_>) -> Result<(), Error> {
        let tx = self.tx.as_ref().ok_or(Error::Stopped)?;
        let text = if self.text {
            metadata(&track)
        } else {
            Ok(String::new())
        };
        let image = track.cover.filter(|_| self.art).map(image).transpose();
        let result = text
            .as_ref()
            .map(|_| ())
            .map_err(|e| *e)
            .and(image.as_ref().map(|_| ()).map_err(|e| *e));
        let text = text.ok().filter(|s| !s.is_empty());
        let image = image.ok().flatten().map(<[u8]>::to_vec);
        *self.pending.lock().map_err(|_| Error::Stopped)? = Some(Update { text, image });
        if matches!(tx.try_send(()), Err(mpsc::TrySendError::Disconnected(_))) {
            return Err(Error::Stopped);
        }
        result
    }
    fn close(&mut self) -> Result<(), Error> {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }
        self.tx = None;
        if let Some(join) = self.join.take() {
            join.join().map_err(|_| Error::Stopped)??
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<(), Error> {
        self.close()
    }
}
impl Drop for TrackWriter {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Use on a dedicated output worker. Drop is a fallback. Call finish to observe expiry failures.
pub struct Current {
    source: Source,
    order: Option<u64>,
    art: Option<FileState>,
    text: Option<FileState>,
    control: Option<FileState>,
}
impl Current {
    /// Monotonically ordered full snapshots. Empty fields clear files. A missing cover is not inherited.
    pub fn track(&mut self, g: u64, order: u64, track: Track<'_>) -> Result<(), Error> {
        self.source.check(g)?;
        if !matches!(self.source, Source::OwnedAudio(_)) {
            return Err(Error::Excluded);
        }
        if self.order.is_some_and(|last| last >= order) {
            return Err(Error::Stale);
        }
        self.order = Some(order);
        let art = self.art.as_mut().map_or(Ok(()), |file| {
            file.update(track.cover.map(image).transpose())
        });
        let text = self.text.as_mut().map_or(Ok(()), |file| {
            let text = metadata(&track);
            file.update(
                text.as_deref()
                    .map(|s| (!s.is_empty()).then_some(s.as_bytes()))
                    .map_err(|e| *e),
            )
        });
        art.and(text)
    }
    pub fn control(&mut self, g: u64, id: &str, remote: &str) -> Result<(), Error> {
        self.source.check(g)?;
        let Some(file) = &mut self.control else {
            return Ok(());
        };
        if !(1..=16).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !(1..=10).contains(&remote.len())
            || !remote.bytes().all(|b| b.is_ascii_digit())
            || remote.parse::<u32>().is_err()
        {
            return file.update(Err(Error::Invalid));
        }
        file.update(Ok(Some(format!("{id}\n{remote}\n").as_bytes())))
    }
    pub fn finish(mut self) -> Result<(), Error> {
        let mut result = Ok(());
        for f in [&mut self.art, &mut self.text, &mut self.control]
            .into_iter()
            .flatten()
        {
            result = result.and(f.expire())
        }
        result
    }
}
fn metadata(t: &Track<'_>) -> Result<String, Error> {
    let mut s = String::new();
    for (name, value) in [("Title", t.title), ("Artist", t.artist), ("Album", t.album)] {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            if value.len() > 4096 || value.chars().any(char::is_control) {
                return Err(Error::Invalid);
            }
            s.push_str(name);
            s.push_str(": ");
            s.push_str(value);
            s.push('\n')
        }
    }
    Ok(s)
}
fn image(cover: Cover<'_>) -> Result<&[u8], Error> {
    let Cover {
        width,
        height,
        encoded,
    } = cover;
    if !(1..=4096).contains(&width)
        || !(1..=4096).contains(&height)
        || width * height * 4 > 32 * 1024 * 1024
        || encoded.len() > 4 * 1024 * 1024
    {
        return Err(Error::Limit);
    }
    let jpeg = encoded.len() > 16
        && encoded.starts_with(&[255, 216, 255])
        && encoded.ends_with(&[255, 217]);
    let png = encoded.len() >= 57
        && encoded.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && encoded[16..20] == width.to_be_bytes()
        && encoded[20..24] == height.to_be_bytes()
        && encoded.ends_with(b"IEND\xaeB\x60\x82");
    if !jpeg && !png {
        return Err(Error::Invalid);
    }
    Ok(encoded)
}
