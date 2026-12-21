//! One-shot output for an operator-selected, trusted local directory. Nothing
//! here is reachable from a listener or accepts a publisher-supplied base path.
use super::{
    Command, Completion, MAX_SEGMENT_BYTES, Output, OutputError, PlaybackController,
    PlaybackSessions, PlaylistStore, Rate, RequestId, SegmentSource, playlist::MAX_PLAYLIST_BYTES,
};
use crate::{
    auth::{Decision, Provider},
    session::ConnectionId,
};
use std::{
    cell::Cell,
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::Path,
    task::Poll,
    time::Duration,
};

const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;

// Pin the playlist directory and never follow the leaf, even across a rename.
#[cfg(unix)]
struct Directory(File);

#[cfg(unix)]
impl Directory {
    fn open(path: &Path) -> io::Result<Self> {
        use nix::{
            fcntl::{OFlag, open},
            sys::stat::Mode,
        };
        let fd = open(
            path,
            OFlag::O_RDONLY | OFlag::O_CLOEXEC | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW,
            Mode::empty(),
        )?;
        Ok(Self(fd.into()))
    }

    fn file(&self, name: &OsStr) -> io::Result<File> {
        use nix::{
            fcntl::{OFlag, openat},
            sys::stat::Mode,
        };
        let flags = OFlag::O_RDONLY
            | OFlag::O_CLOEXEC
            | OFlag::O_NOFOLLOW
            | OFlag::O_NONBLOCK
            | OFlag::O_NOCTTY;
        Ok(openat(&self.0, name, flags, Mode::empty())?.into())
    }
}

#[cfg(windows)]
struct Directory(std::path::PathBuf);

#[cfg(windows)]
impl Directory {
    fn open(path: &Path) -> io::Result<Self> {
        use std::path::{Component, Prefix};
        if let Some(Component::Prefix(prefix)) = path.components().next()
            && !matches!(prefix.kind(), Prefix::Disk(_))
        {
            return Err(INVALID.into()); // No UNC or device namespace.
        }
        Ok(Self(path.to_owned()))
    }

    fn file(&self, name: &OsStr) -> io::Result<File> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const REPARSE_POINT: u32 = 0x400;
        let file = File::options()
            .read(true)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(self.0.join(name))?;
        if file.metadata()?.file_attributes() & REPARSE_POINT != 0 {
            return Err(INVALID.into());
        }
        Ok(file)
    }
}

fn read(dir: &Directory, name: &OsStr, limit: usize) -> io::Result<Vec<u8>> {
    let file = dir.file(name)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    file.take(meta.len() + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err(INVALID.into());
    }
    Ok(bytes)
}

// A local file selection authorizes only this one finite replay. It is not
// a network authorization provider and holds no credentials.
struct LocalFile;
impl Provider for LocalFile {
    fn poll(&mut self, _: Duration) -> Poll<Decision> {
        Poll::Ready(Decision::Granted {
            expires_at: Duration::MAX,
        })
    }
}

// Defer disk I/O until the registry has returned the dispatch ticket.
#[derive(Default)]
struct ReadSlot(Cell<Option<(RequestId, String)>>);
impl SegmentSource for &ReadSlot {
    fn start(&mut self, id: RequestId, uri: &str) {
        self.0.set(Some((id, uri.to_owned())));
    }
    fn cancel(&mut self, _: &RequestId) {
        self.0.take();
    }
}

struct TransportStream<W>(W);
impl<W: Write> Output for TransportStream<W> {
    fn apply(&mut self, command: Command<'_>) -> Result<(), OutputError> {
        match command {
            Command::Seek {
                segment, offset, ..
            } if offset.is_zero() => {
                // Check every packet before exposing any of this segment. This
                // is a framing and scrambling check, not a codec validator.
                let (packets, remainder) = segment.as_chunks::<188>();
                if !remainder.is_empty()
                    || packets.iter().any(|p| {
                        p[0] != 0x47
                            || p[1] & 0x80 != 0
                            || p[3] & 0xc0 != 0
                            || match p[3] & 0x30 {
                                0x10 => false,       // payload only
                                0x20 => p[4] != 183, // adaptation only
                                0x30 => p[4] > 182,  // both
                                _ => true,
                            }
                    })
                {
                    return Err(OutputError);
                }
                self.0.write_all(segment).map_err(|_| OutputError)
            }
            Command::Rate(Rate::Normal) => Ok(()),
            Command::Stop => self.0.flush().map_err(|_| OutputError),
            _ => Err(OutputError),
        }
    }
}

/// Copy a trusted, finite clear media playlist to `out` in manifest order.
/// An error may leave an already-written prefix. No URI resolution or decoding.
pub fn write_hls(path: &Path, out: impl Write) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = Directory::open(parent)?;
    let bytes = read(&dir, path.file_name().ok_or(INVALID)?, MAX_PLAYLIST_BYTES)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| INVALID)?;
    let store = PlaylistStore::parse([("und", text)]).map_err(|_| INVALID)?;
    let starts = store.starts();
    let slot = ReadSlot::default();
    let mut sessions = PlaybackSessions::new(1, Duration::from_secs(1));
    let owner = sessions
        .connect(ConnectionId(1), LocalFile)
        .map_err(|_| INVALID)?;
    sessions.advance_to(Duration::ZERO).map_err(|_| INVALID)?;
    sessions
        .start(&owner, || {
            PlaybackController::new(store, &slot, TransportStream(out))
        })
        .map_err(|_| INVALID)?;
    sessions
        .set_rate(&owner, Rate::Normal)
        .map_err(|_| INVALID)?;
    for position in starts {
        let ticket = sessions.seek(&owner, position).map_err(|_| INVALID)?;
        let (id, name) = slot.0.take().ok_or(INVALID)?;
        let data = read(&dir, name.as_ref(), MAX_SEGMENT_BYTES)?;
        if !matches!(
            sessions.complete(&owner, &ticket, &id, Ok(&data)),
            Ok(Completion::Applied)
        ) {
            return Err(INVALID.into());
        }
    }
    sessions
        .stop(&owner)
        .map_err(|_| io::Error::other("HLS output flush failed"))
}
