//! All leaves are relative to a pinned, trusted, operator-private directory.
use super::{Error, Limits};
use nix::{
    fcntl::{AtFlags, OFlag, open, openat, renameat},
    sys::stat::{Mode, fstatat},
    unistd::{UnlinkatFlags, linkat, unlinkat},
};
use std::{
    fs::File,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

pub(super) fn name(s: &str) -> Result<(), Error> {
    if s.is_empty()
        || s.len() > 96
        || s.starts_with('.')
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}
pub(super) fn directory(path: &Path) -> Result<Arc<File>, Error> {
    let flags = OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
    if path.as_os_str().is_empty() {
        return Err(Error::Invalid);
    }
    let mut dir = open(
        if path.is_absolute() { "/" } else { "." },
        flags,
        Mode::empty(),
    )?;
    for part in path.components() {
        match part {
            Component::Normal(n) => dir = openat(&dir, n, flags, Mode::empty())?,
            Component::RootDir | Component::CurDir => (),
            _ => return Err(Error::Invalid),
        }
    }
    let dir = File::from(dir);
    if dir.metadata()?.mode() & 0o077 != 0 {
        return Err(Error::Invalid);
    }
    Ok(Arc::new(dir))
}
#[derive(Clone)]
pub(super) struct Destination {
    pub dir: Arc<File>,
    pub base: String,
    pub budget: Limits,
    next: Arc<AtomicU64>,
}
impl Destination {
    pub fn new(path: &Path, base: &str, budget: Limits) -> Result<Self, Error> {
        name(base)?;
        budget.validate()?;
        Ok(Self {
            dir: directory(path)?,
            base: base.into(),
            budget,
            next: Arc::new(AtomicU64::new(1)),
        })
    }
    pub fn create(&mut self, suffix: &str, numbered: bool) -> Result<Pending, Error> {
        let next = self.next.fetch_add(1, Ordering::Relaxed);
        if next > u64::from(self.budget.files) {
            return Err(Error::Limit);
        }
        let filename = if numbered {
            format!("{}.{}.{suffix}", self.base, next)
        } else {
            format!("{}.{suffix}", self.base)
        };
        Pending::new(self.dir.clone(), filename)
    }
}

pub(super) struct Pending {
    pub dir: Arc<File>,
    pub file: File,
    pub target: String,
    temp: String,
    pub len: u32,
}
impl Pending {
    pub fn new(dir: Arc<File>, target: String) -> Result<Self, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temp = format!(
            ".openplayd-{}-{}.part",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let file = openat(
            &*dir,
            temp.as_str(),
            OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::S_IRUSR | Mode::S_IWUSR,
        )?;
        let pending = Self {
            dir,
            file: file.into(),
            target,
            temp,
            len: 0,
        };
        pending
            .file
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
        if pending.dir.metadata()?.uid() != pending.file.metadata()?.uid() {
            return Err(Error::Storage);
        }
        Ok(pending)
    }
    pub fn append(&mut self, bytes: &[u8], budget: &mut Limits) -> Result<(), Error> {
        budget.charge(bytes.len())?;
        self.file.write_all(bytes)?;
        self.len += bytes.len() as u32;
        Ok(())
    }
    fn owns(&self, path: &str, links: u64) -> Result<(), Error> {
        let st = fstatat(&*self.dir, path, AtFlags::AT_SYMLINK_NOFOLLOW)?;
        let m = self.file.metadata()?;
        #[allow(clippy::unnecessary_cast)]
        if st.st_ino != m.ino()
            || st.st_dev as u64 != m.dev()
            || m.nlink() != links
            || (path != self.temp && m.mode() & 0o777 != 0o600)
        {
            return Err(Error::Storage);
        }
        Ok(())
    }
    pub fn publish(mut self) -> Result<(), Error> {
        self.link()
    }
    fn link(&mut self) -> Result<(), Error> {
        self.file.sync_data()?;
        if self.file.metadata()?.mode() & 0o777 != 0o600 {
            return Err(Error::Storage);
        }
        self.owns(&self.temp, 1)?;
        linkat(
            &*self.dir,
            self.temp.as_str(),
            &*self.dir,
            self.target.as_str(),
            AtFlags::empty(),
        )?;
        self.remove(2)
    }
    pub fn replace(mut self, old: Option<&Self>) -> Result<Self, Error> {
        if let Some(old) = old {
            self.file.sync_data()?;
            if self.file.metadata()?.mode() & 0o777 != 0o600 {
                return Err(Error::Storage);
            }
            self.owns(&self.temp, 1)?;
            old.owns(&self.target, 1)?;
            renameat(
                &*self.dir,
                self.temp.as_str(),
                &*self.dir,
                self.target.as_str(),
            )?;
            self.temp.clear();
        } else {
            self.link()?;
        }
        Ok(self)
    }
    pub fn expire(&self) -> Result<(), Error> {
        self.owns(&self.target, 1).map_err(|_| Error::Cleanup)?;
        unlinkat(&*self.dir, self.target.as_str(), UnlinkatFlags::NoRemoveDir)
            .map_err(|_| Error::Cleanup)
    }
    fn remove(&mut self, links: u64) -> Result<(), Error> {
        if !self.temp.is_empty() {
            self.owns(&self.temp, links).map_err(|_| Error::Cleanup)?;
            unlinkat(&*self.dir, self.temp.as_str(), UnlinkatFlags::NoRemoveDir)
                .map_err(|_| Error::Cleanup)?;
            self.temp.clear()
        }
        Ok(())
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.remove(1);
    }
}
