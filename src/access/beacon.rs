//! Unix handoff only, never a Bluetooth transport. Use a trusted parent
//! directory. Pin it for both publication and cleanup, even across renames.
use super::Error;
use nix::{
    fcntl::{AtFlags, OFlag, openat},
    sys::stat::{Mode, fstat, fstatat},
    unistd::{UnlinkatFlags, linkat, unlinkat},
};
use std::{
    fs::{File, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// The open file prevents inode reuse while this guard exists.
pub struct Beacon {
    directory: File,
    name: PathBuf,
    file: File,
}

impl Beacon {
    /// No overwrite, even for stale files or dangling symlinks. Publish a
    /// complete owner-only file by linking a staged file in the same directory.
    pub fn create(path: &Path, port: u16, pid: u32, invocation: &[u8]) -> Result<Self, Error> {
        if port == 0
            || pid == 0
            || !(1..=4096).contains(&invocation.len())
            || invocation.contains(&0)
        {
            return Err(Error::Beacon);
        }
        Self::publish(path, |file| {
            file.write_all(&port.to_ne_bytes())?;
            file.write_all(&pid.to_ne_bytes())?;
            file.write_all(invocation)
        })
    }

    fn publish(
        path: &Path,
        write: impl FnOnce(&mut File) -> std::io::Result<()>,
    ) -> Result<Self, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::path::absolute(path).map_err(|_| Error::Beacon)?;
        let parent = path.parent().ok_or(Error::Beacon)?;
        let name = PathBuf::from(path.file_name().ok_or(Error::Beacon)?);
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags((OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW).bits())
            .open(parent)
            .map_err(|_| Error::Beacon)?;
        if directory.metadata().map_err(|_| Error::Beacon)?.mode() & 0o022 != 0 {
            return Err(Error::Beacon);
        }
        let tmp = PathBuf::from(format!(
            ".openplayd-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if name == tmp {
            return Err(Error::Beacon);
        }
        let flags = OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_CLOEXEC;
        let fd = openat(
            &directory,
            tmp.as_path(),
            flags,
            Mode::S_IRUSR | Mode::S_IWUSR,
        )
        .map_err(|_| Error::Beacon)?;
        let mut staged = Self {
            directory,
            name: tmp,
            file: File::from(fd),
        };
        write(&mut staged.file).map_err(|_| Error::Beacon)?;
        let directory = staged.directory.try_clone().map_err(|_| Error::Beacon)?;
        let file = staged.file.try_clone().map_err(|_| Error::Beacon)?;
        linkat(
            &directory,
            staged.name.as_path(),
            &directory,
            name.as_path(),
            AtFlags::empty(),
        )
        .map_err(|_| Error::Beacon)?;
        Ok(Self {
            directory,
            name,
            file,
        })
    }
}

impl Drop for Beacon {
    fn drop(&mut self) {
        let name = self.name.as_path();
        if let Ok(ours) = fstat(&self.file)
            && let Ok(current) = fstatat(&self.directory, name, AtFlags::AT_SYMLINK_NOFOLLOW)
            && (ours.st_dev, ours.st_ino) == (current.st_dev, current.st_ino)
        {
            let _ = unlinkat(&self.directory, name, UnlinkatFlags::NoRemoveDir);
        }
    }
}

#[test]
fn interrupted_write_removes_staging_file_and_never_publishes() {
    use std::{fs, os::unix::fs::DirBuilderExt};
    let dir = std::env::temp_dir().join(format!("m11-write-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let mut attempted = false;
    let result = Beacon::publish(&dir.join("handoff"), |file| {
        file.write_all(&[1, 2])?;
        attempted = true;
        Err(std::io::ErrorKind::WriteZero.into())
    });
    assert!(attempted && result.is_err());
    fs::remove_dir(dir).unwrap();
}
