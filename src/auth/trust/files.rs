//! Unix storage. Walk from the root without following links, then operate only
//! relative to the held private directory. Never truncate a published file.
use super::Error;
use nix::{
    errno::Errno,
    fcntl::{OFlag, openat, renameat},
    sys::stat::{Mode, mkdirat},
    unistd::{UnlinkatFlags, geteuid, unlinkat},
};
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

const NAME: &str = "pairings.json";
// 64 records, each with <= 256 identifier bytes and a 32-byte key as JSON arrays.
const LIMIT: u64 = 96 * 1024;

pub(super) struct Directory(File);

impl Directory {
    pub fn open(path: &Path, create: bool) -> Result<(Self, bool), Error> {
        let mut components = path.components().peekable();
        if components.next() != Some(Component::RootDir) || components.peek().is_none() {
            return Err(Error::Storage);
        }
        let mut parent = File::open("/").map_err(|_| Error::Storage)?;
        let mut fresh = false;
        while let Some(part) = components.next() {
            let Component::Normal(name) = part else {
                return Err(Error::Storage);
            };
            let metadata = parent.metadata().map_err(|_| Error::Storage)?;
            if (metadata.uid() != 0 && metadata.uid() != geteuid().as_raw())
                || (metadata.mode() & 0o022 != 0 && metadata.mode() & 0o1000 == 0)
            {
                return Err(Error::Storage);
            }
            let flags = OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
            let open = || openat(&parent, name, flags, Mode::empty());
            parent = File::from(match open() {
                Ok(fd) => fd,
                Err(Errno::ENOENT) if create => {
                    mkdirat(&parent, name, Mode::S_IRWXU).map_err(|_| Error::Storage)?;
                    fresh = components.peek().is_none();
                    parent.sync_all().map_err(|_| Error::Storage)?;
                    open().map_err(|_| Error::Storage)?
                }
                Err(_) => return Err(Error::Storage),
            });
        }
        let dir = Self(parent);
        dir.check()?;
        Ok((dir, fresh))
    }

    fn check(&self) -> Result<(), Error> {
        let m = self.0.metadata().map_err(|_| Error::Storage)?;
        if m.uid() != geteuid().as_raw() || m.mode() & 0o7777 != 0o700 || m.nlink() == 0 {
            return Err(Error::Storage);
        }
        Ok(())
    }

    /// Fail rather than racing another writer or waiting on a stalled one.
    pub fn exclusive<T>(&self, update: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        self.check()?;
        self.0.try_lock().map_err(|_| Error::Storage)?;
        let result = update();
        self.0.unlock().map_err(|_| Error::Storage)?;
        result
    }

    fn file(&self, name: &str, access: OFlag) -> Result<File, Error> {
        let flags = access | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK;
        let mode = Mode::S_IRUSR | Mode::S_IWUSR;
        let file = File::from(openat(&self.0, name, flags, mode).map_err(|_| Error::Storage)?);
        let m = file.metadata().map_err(|_| Error::Storage)?;
        if !m.is_file()
            || m.uid() != geteuid().as_raw()
            || m.mode() & 0o7777 != 0o600
            || m.nlink() != 1
            || m.len() > LIMIT
        {
            return Err(Error::Storage);
        }
        Ok(file)
    }

    pub fn read(&self) -> Result<Vec<u8>, Error> {
        self.check()?;
        let file = self.file(NAME, OFlag::O_RDONLY)?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Storage)?;
        if bytes.len() as u64 > LIMIT {
            return Err(Error::Storage);
        }
        Ok(bytes)
    }

    pub fn publish(&self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() as u64 > LIMIT {
            return Err(Error::Storage);
        }
        self.replace(|file| file.write_all(bytes).map_err(|_| Error::Storage))
    }

    fn replace(&self, write: impl FnOnce(&mut File) -> Result<(), Error>) -> Result<(), Error> {
        let name = format!(".pending-{}", super::token());
        let mut file = self.file(&name, OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_WRONLY)?;
        let result = (|| {
            write(&mut file)?;
            file.sync_all().map_err(|_| Error::Storage)?;
            self.check()?;
            renameat(&self.0, name.as_str(), &self.0, NAME).map_err(|_| Error::Storage)?;
            self.0.sync_all().map_err(|_| Error::Storage)
        })();
        if result.is_err() {
            let _ = unlinkat(&self.0, name.as_str(), UnlinkatFlags::NoRemoveDir);
        }
        result
    }
}

#[test]
fn failed_write_never_replaces_the_previous_registry() {
    let path = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(super::token());
    let (dir, fresh) = Directory::open(&path, true).unwrap();
    assert!(fresh);
    dir.publish(b"previous").unwrap();
    let result = dir.replace(|file| {
        file.write_all(b"partial").unwrap();
        Err(Error::Storage)
    });
    assert_eq!(result, Err(Error::Storage));
    assert_eq!(dir.read().unwrap(), b"previous");
    assert_eq!(std::fs::read_dir(&path).unwrap().count(), 1);
    std::fs::remove_dir_all(path).unwrap();
}
