//! The CLI never accepts a secret, credential path or executable from a sender.
use super::{Credentials, Error, Keys};
#[cfg(any(target_os = "macos", target_os = "linux", test))]
use {cidermill_airplay::SigningKey, zeroize::Zeroizing};

/// macOS: an insert-only generic password in the operator's default Keychain.
/// Linux: the administrator must provision independent random keys using
/// LoadCredentialEncrypted for openplayd.service. Other platforms refuse.
pub struct System;

#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn decode(bytes: &[u8]) -> Result<Keys, Error> {
    if bytes.len() != 64 {
        return Err(Error::Credentials);
    }
    let (a, b) = bytes.split_at(32);
    if a == [0; 32] || b == [0; 32] || a == b {
        return Err(Error::Credentials);
    }
    Ok(Keys {
        receiver: SigningKey::try_from(a).map_err(|_| Error::Credentials)?,
        registry: SigningKey::try_from(b).map_err(|_| Error::Credentials)?,
    })
}

#[cfg(target_os = "macos")]
const SERVICE: &str = "org.openplayd.pairing.v1";

#[cfg(target_os = "macos")]
impl Credentials for System {
    fn provision(&self, reference: &str) -> Result<Keys, Error> {
        let keychain = security_framework::os::macos::keychain::SecKeychain::default()
            .map_err(|_| Error::Credentials)?;
        let keys = Keys::generate();
        let mut bytes = Zeroizing::new([0u8; 64]);
        bytes[..32].copy_from_slice(keys.receiver.as_bytes());
        bytes[32..].copy_from_slice(keys.registry.as_bytes());
        keychain
            .add_generic_password(SERVICE, reference, &bytes[..])
            .map_err(|_| Error::Credentials)?;
        Ok(keys)
    }

    fn load(&self, reference: &str) -> Result<Keys, Error> {
        let keychain = security_framework::os::macos::keychain::SecKeychain::default()
            .map_err(|_| Error::Credentials)?;
        let (bytes, _) = keychain
            .find_generic_password(SERVICE, reference)
            .map_err(|_| Error::Credentials)?;
        decode(bytes.as_ref())
    }
}

#[cfg(not(target_os = "macos"))]
impl Credentials for System {
    fn provision(&self, reference: &str) -> Result<Keys, Error> {
        self.load(reference)
    }

    #[cfg(not(target_os = "linux"))]
    fn load(&self, _: &str) -> Result<Keys, Error> {
        Err(Error::Credentials)
    }

    #[cfg(target_os = "linux")]
    fn load(&self, _: &str) -> Result<Keys, Error> {
        use nix::{
            fcntl::{OFlag, openat},
            sys::{
                stat::Mode,
                statfs::{FsType, TMPFS_MAGIC, fstatfs},
                statvfs::{FsFlags, fstatvfs},
            },
            unistd::geteuid,
        };
        use std::{fs::File, io::Read, os::unix::fs::MetadataExt};

        // Trust the administrator's unit configuration, not an environment
        // variable or an arbitrary readable file. Check each opened descriptor.
        let fail = |_| Error::Credentials;
        let mut dir = File::open("/").map_err(fail)?;
        let safe = OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK;
        for part in ["run", "credentials", "openplayd.service"] {
            dir = File::from(
                openat(&dir, part, safe | OFlag::O_DIRECTORY, Mode::empty())
                    .map_err(|_| Error::Credentials)?,
            );
            let m = dir.metadata().map_err(fail)?;
            if m.uid() != 0 || m.mode() & 0o022 != 0 {
                return Err(Error::Credentials);
            }
        }
        let mut file = File::from(
            openat(
                &dir,
                "openplayd.keys",
                safe | OFlag::O_RDONLY,
                Mode::empty(),
            )
            .map_err(|_| Error::Credentials)?,
        );
        // RAMFS_MAGIC from Linux magic.h is not exposed as a nix constant.
        let ramfs = FsType(0x8584_58f6u32 as _);
        let kind = fstatfs(&file)
            .map_err(|_| Error::Credentials)?
            .filesystem_type();
        let flags = fstatvfs(&file).map_err(|_| Error::Credentials)?.flags();
        if (kind != TMPFS_MAGIC && kind != ramfs)
            || !flags.contains(
                FsFlags::ST_RDONLY | FsFlags::ST_NODEV | FsFlags::ST_NOEXEC | FsFlags::ST_NOSUID,
            )
        {
            return Err(Error::Credentials);
        }
        check_file(&file, geteuid().as_raw())?;
        let mut bytes = Zeroizing::new([0u8; 64]);
        file.read_exact(&mut bytes[..]).map_err(fail)?;
        decode(&bytes[..])
    }
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn check_file(file: &std::fs::File, owner: u32) -> Result<(), Error> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata().map_err(|_| Error::Credentials)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != owner
        || m.mode() & 0o7777 != 0o400
        || m.len() != 64
    {
        return Err(Error::Credentials);
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn credential_descriptor_rejects_wrong_length_owner_permissions_and_links() {
    use std::{
        fs::{self, File},
        os::unix::fs::PermissionsExt,
    };
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(super::token());
    fs::create_dir(&dir).unwrap();
    let path = dir.join("invalid");
    // Only invalid all-zero padding, never write even synthetic keys.
    fs::write(&path, [0; 63]).unwrap();
    let owner = nix::unistd::geteuid().as_raw();
    let check = |uid| check_file(&File::open(&path).unwrap(), uid);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(check(owner).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&path, [0; 64]).unwrap();
    assert!(check(owner).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(check(owner.wrapping_add(1)).is_err());
    assert!(check(owner).is_ok());
    fs::hard_link(&path, dir.join("alias")).unwrap();
    assert!(check(owner).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn credential_bundle_requires_exactly_two_distinct_keys() {
    let mut bytes = Zeroizing::new([0u8; 65]);
    assert!(decode(&bytes[..64]).is_err());
    bytes.fill(1);
    assert!(decode(&bytes[..64]).is_err());
    bytes[32..].fill(2);
    assert!(decode(&bytes[..63]).is_err());
    assert!(decode(&bytes[..]).is_err());
    let keys = decode(&bytes[..64]).unwrap();
    assert!(keys.receiver.verifying_key() != keys.registry.verifying_key());
}
