//! Explicit persistent pairing. A private registry contains only the receiver's
//! public identity, an OS credential reference and sender verification records.
//! Only a successful M8 PIN exchange can add a record. No grant is serialized.
use cidermill_airplay::{
    OsRng, SigningKey, VerifyingKey, rand_core::Rng, receiver::ReceiverIdentity,
};
use ed25519_dalek::{Signature, Signer};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(unix)]
mod files;
#[cfg(unix)]
use files::Directory;
mod os;
pub use os::System;

// No fallback to a filesystem with unreviewed ownership/ACL semantics.
#[cfg(not(unix))]
struct Directory;
#[cfg(not(unix))]
impl Directory {
    fn open(_: &Path, _: bool) -> Result<(Self, bool), Error> {
        Err(Error::Storage)
    }
    fn exclusive<T>(&self, _: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        Err(Error::Storage)
    }
    fn read(&self) -> Result<Vec<u8>, Error> {
        Err(Error::Storage)
    }
    fn publish(&self, _: &[u8]) -> Result<(), Error> {
        Err(Error::Storage)
    }
}

const MAX_SENDERS: usize = 64;

/// Deliberately contains neither paths nor underlying provider errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Storage,
    Credentials,
    Corrupt,
    Full,
    Conflict,
    Revoked,
    Unknown,
}

/// Separate long-term keys. Only a protected credential provider may save them.
#[derive(Clone)]
pub struct Keys {
    pub receiver: SigningKey,
    pub registry: SigningKey,
}

impl Keys {
    pub fn generate() -> Self {
        Self {
            receiver: SigningKey::generate(&mut OsRng),
            registry: SigningKey::generate(&mut OsRng),
        }
    }
}

/// Trusted host boundary. Save a new item privately and durably or fail. Never
/// write plaintext keys to files, logs or arguments. Load must never provision.
pub trait Credentials {
    /// Create a new protected item or select a dedicated, preprovisioned one.
    fn provision(&self, reference: &str) -> Result<Keys, Error>;
    fn load(&self, reference: &str) -> Result<Keys, Error>;
}

fn token() -> String {
    let mut bytes = [0; 16];
    OsRng.fill_bytes(&mut bytes);
    format!("{:032x}", u128::from_be_bytes(bytes))
}

fn valid_token(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    handle: String,
    id: Vec<u8>,
    key: [u8; 32],
    #[serde(skip)]
    revoked: Arc<AtomicBool>,
}

impl Record {
    fn valid(&self) -> bool {
        valid_token(&self.handle)
            && (1..=256).contains(&self.id.len())
            && VerifyingKey::from_bytes(&self.key).is_ok_and(|key| !key.is_weak())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    version: u8,
    reference: String,
    device_id: String,
    pairing_id: String,
    public_key: [u8; 32],
    epoch: u64,
    records: Vec<Record>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    registry: Registry,
    signature: Vec<u8>,
}

impl Signed {
    fn read(dir: &Directory) -> Result<Self, Error> {
        let data: Self = serde_json::from_slice(&dir.read()?).map_err(|_| Error::Corrupt)?;
        let r = &data.registry;
        if r.version != 1 || !valid_token(&r.reference) || r.records.len() > MAX_SENDERS {
            return Err(Error::Corrupt);
        }
        Ok(data)
    }

    fn verify(self, key: &VerifyingKey) -> Result<Registry, Error> {
        let r = self.registry;
        let signature =
            Signature::try_from(self.signature.as_slice()).map_err(|_| Error::Corrupt)?;
        let message = serde_json::to_vec(&r).map_err(|_| Error::Corrupt)?;
        key.verify_strict(&message, &signature)
            .map_err(|_| Error::Corrupt)?;
        for (i, record) in r.records.iter().enumerate() {
            if !record.valid()
                || r.records[..i].iter().any(|other| {
                    other.handle == record.handle
                        || other.id == record.id
                        || other.key == record.key
                })
            {
                return Err(Error::Corrupt);
            }
        }
        Ok(r)
    }

    fn write(dir: &Directory, registry: &Registry, key: &SigningKey) -> Result<(), Error> {
        let message = serde_json::to_vec(registry).map_err(|_| Error::Storage)?;
        let data = Self {
            signature: key.sign(&message).to_bytes().to_vec(),
            registry: registry.clone(),
        };
        dir.publish(&serde_json::to_vec(&data).map_err(|_| Error::Storage)?)
    }
}

struct State {
    registry: Registry,
    checked: Instant,
}

impl State {
    fn install(&mut self, mut next: Registry) {
        for old in &self.registry.records {
            if let Some(kept) = next
                .records
                .iter_mut()
                .find(|r| r.handle == old.handle && r.id == old.id && r.key == old.key)
            {
                kept.revoked = old.revoked.clone();
            } else {
                old.revoked.store(true, Ordering::Release);
            }
        }
        self.registry = next;
        self.checked = Instant::now();
    }
}

struct Inner {
    dir: Directory,
    identity: ReceiverIdentity,
    integrity: SigningKey,
    state: Mutex<State>,
}

/// Clone for the local operator before handing the store to the receiver.
#[derive(Clone)]
pub struct Store(Arc<Inner>);

impl Store {
    /// Use an absolute, dedicated directory. Create the identity only when the
    /// directory is new. Missing data in an existing directory is a hard error.
    pub fn open(directory: &Path, credentials: &impl Credentials) -> Result<Self, Error> {
        Self::start(directory, credentials, true)
    }

    /// Open for management without provisioning a missing store.
    pub fn existing(directory: &Path, credentials: &impl Credentials) -> Result<Self, Error> {
        Self::start(directory, credentials, false)
    }

    fn start(
        directory: &Path,
        credentials: &impl Credentials,
        create: bool,
    ) -> Result<Self, Error> {
        let (dir, fresh) = Directory::open(directory, create)?;
        let (registry, keys) = dir.exclusive(|| {
            if fresh {
                let identity = ReceiverIdentity::generate("openplayd", &mut OsRng);
                let reference = token();
                let keys = credentials.provision(&reference)?;
                let registry = Registry {
                    version: 1,
                    reference,
                    public_key: keys.receiver.verifying_key().to_bytes(),
                    device_id: identity.device_id,
                    pairing_id: identity.pairing_id,
                    epoch: 0,
                    records: Vec::new(),
                };
                let loaded = credentials.load(&registry.reference)?;
                if loaded.receiver.verifying_key() == loaded.registry.verifying_key()
                    || loaded.receiver.verifying_key() != keys.receiver.verifying_key()
                    || loaded.registry.verifying_key() != keys.registry.verifying_key()
                {
                    return Err(Error::Credentials);
                }
                Signed::write(&dir, &registry, &keys.registry)?;
                return Ok((registry, loaded));
            }
            let data = Signed::read(&dir)?;
            let keys = credentials.load(&data.registry.reference)?;
            let registry = data.verify(&keys.registry.verifying_key())?;
            if registry.public_key != keys.receiver.verifying_key().to_bytes()
                || keys.registry.verifying_key() == keys.receiver.verifying_key()
            {
                return Err(Error::Credentials);
            }
            Ok((registry, keys))
        })?;
        let identity = ReceiverIdentity::new(
            "openplayd",
            &registry.device_id,
            &registry.pairing_id,
            keys.receiver,
        );
        Ok(Self(Arc::new(Inner {
            dir,
            identity,
            integrity: keys.registry,
            state: Mutex::new(State {
                registry,
                checked: Instant::now(),
            }),
        })))
    }

    pub(super) fn identity(&self) -> ReceiverIdentity {
        self.0.identity.clone()
    }

    fn reload(&self, state: &mut State) -> Result<(), Error> {
        let next = Signed::read(&self.0.dir)?.verify(&self.0.integrity.verifying_key())?;
        if next.reference != state.registry.reference || next.epoch < state.registry.epoch {
            return Err(Error::Corrupt);
        }
        state.install(next);
        Ok(())
    }

    /// Poll out-of-process revocations off the nonblocking registry thread.
    pub fn refresh(&self) -> Result<(), Error> {
        let mut state = self.0.state.lock().map_err(|_| Error::Storage)?;
        if state.checked.elapsed() >= Duration::from_millis(200) {
            self.reload(&mut state)?;
        }
        Ok(())
    }

    fn update(&self, edit: impl FnOnce(&mut Registry) -> Result<(), Error>) -> Result<(), Error> {
        let mut state = self.0.state.lock().map_err(|_| Error::Storage)?;
        self.0.dir.exclusive(|| {
            self.reload(&mut state)?;
            let mut next = state.registry.clone();
            edit(&mut next)?;
            Signed::write(&self.0.dir, &next, &self.0.integrity)?;
            state.install(next);
            Ok(())
        })
    }

    /// Return opaque local handles only, never network identifiers or keys.
    pub fn list(&self) -> Result<Vec<String>, Error> {
        let mut state = self.0.state.lock().map_err(|_| Error::Storage)?;
        self.reload(&mut state)?;
        Ok(state
            .registry
            .records
            .iter()
            .map(|r| r.handle.clone())
            .collect())
    }

    pub fn forget(&self, handle: &str) -> Result<(), Error> {
        self.remove(Some(handle))
    }

    pub fn forget_all(&self) -> Result<(), Error> {
        self.remove(None)
    }

    fn remove(&self, handle: Option<&str>) -> Result<(), Error> {
        self.update(|r| {
            let count = r.records.len();
            r.records
                .retain(|row| handle.is_some_and(|h| row.handle != h));
            if handle.is_some() && count == r.records.len() {
                return Err(Error::Unknown);
            }
            r.epoch = r.epoch.checked_add(1).ok_or(Error::Storage)?;
            Ok(())
        })
    }

    pub(super) fn attempt(&self) -> Attempt {
        let epoch = self.0.state.lock().ok().map(|s| s.registry.epoch);
        Attempt {
            store: self.clone(),
            epoch,
        }
    }
}

/// A forget invalidates outstanding attempts. A completed grant instead holds
/// its particular registration's cancellation flag, not a global generation.
pub(super) struct Attempt {
    store: Store,
    epoch: Option<u64>,
}

impl Attempt {
    pub fn enroll(&self, id: Vec<u8>, key: [u8; 32]) -> Result<(), Error> {
        self.store.update(|r| {
            if self.epoch != Some(r.epoch) {
                return Err(Error::Revoked);
            }
            let record = Record {
                handle: token(),
                id,
                key,
                revoked: Arc::default(),
            };
            if !record.valid() {
                return Err(Error::Conflict);
            }
            for old in &r.records {
                if old.id == record.id && old.key == key {
                    return Ok(());
                }
                if old.id == record.id || old.key == key || old.handle == record.handle {
                    return Err(Error::Conflict);
                }
            }
            if r.records.len() == MAX_SENDERS {
                return Err(Error::Full);
            }
            r.records.push(record);
            Ok(())
        })
    }

    pub fn lookup(&self, id: &[u8]) -> Option<[u8; 32]> {
        let state = self.store.0.state.lock().ok()?;
        state
            .registry
            .records
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.key)
    }

    pub fn grant(&self, id: &[u8]) -> Result<Arc<AtomicBool>, Error> {
        let mut state = self.store.0.state.lock().map_err(|_| Error::Storage)?;
        self.store.reload(&mut state)?;
        if self.epoch != Some(state.registry.epoch) {
            return Err(Error::Revoked);
        }
        state
            .registry
            .records
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.revoked.clone())
            .ok_or(Error::Revoked)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink, path::PathBuf};

    struct Fixture(PathBuf, Mutex<Option<Keys>>);

    impl Credentials for Fixture {
        fn provision(&self, _: &str) -> Result<Keys, Error> {
            let keys = Keys::generate();
            *self.1.lock().unwrap() = Some(keys.clone());
            Ok(keys)
        }
        fn load(&self, _: &str) -> Result<Keys, Error> {
            self.1.lock().unwrap().clone().ok_or(Error::Credentials)
        }
    }

    impl Fixture {
        fn new() -> Self {
            Self(
                std::env::temp_dir().canonicalize().unwrap().join(token()),
                Mutex::default(),
            )
        }
        fn open(&self) -> Result<Store, Error> {
            Store::open(&self.0, self)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn public() -> [u8; 32] {
        SigningKey::generate(&mut OsRng).verifying_key().to_bytes()
    }

    #[test]
    fn management_never_provisions_and_restart_requires_both_original_keys() {
        let f = Fixture::new();
        assert!(Store::existing(&f.0, &f).is_err());
        assert!(!f.0.exists());
        let store = f.open().unwrap();
        store.attempt().enroll(vec![3], public()).unwrap();
        let file = f.0.join("pairings.json");
        let before = fs::read(&file).unwrap();
        let original = f.load("").unwrap();
        for change_receiver in [true, false] {
            let mut keys = original.clone();
            if change_receiver {
                keys.receiver = SigningKey::generate(&mut OsRng);
            } else {
                keys.registry = SigningKey::generate(&mut OsRng);
            }
            *f.1.lock().unwrap() = Some(keys);
            assert!(f.open().is_err());
            assert!(before == fs::read(&file).unwrap());
        }
        *f.1.lock().unwrap() = Some(original);
        assert_eq!(f.open().unwrap().list().unwrap().len(), 1);
        fs::write(&file, vec![b' '; 96 * 1024 + 1]).unwrap();
        assert!(matches!(f.open(), Err(Error::Storage)));
    }

    #[test]
    fn full_conflict_and_late_enrollment_do_not_displace_records() {
        let f = Fixture::new();
        let store = f.open().unwrap();
        let attempt = store.attempt();
        for i in 0..64 {
            attempt.enroll(vec![i; 256], public()).unwrap();
        }
        let before = store.list().unwrap();
        assert_eq!(before.len(), 64);
        assert_eq!(attempt.enroll(vec![0; 256], public()), Err(Error::Conflict));
        assert_eq!(attempt.enroll(vec![64], public()), Err(Error::Full));
        assert!(f.open().unwrap().list().unwrap() == before);
        f.open().unwrap().forget(&before[0]).unwrap();
        assert_eq!(attempt.enroll(vec![0; 256], public()), Err(Error::Revoked));
        assert!(store.list().unwrap() == before[1..]);
    }

    #[test]
    fn interrupted_write_busy_lock_links_and_valid_json_tamper() {
        let f = Fixture::new();
        let store = f.open().unwrap();
        let attempt = store.attempt();
        attempt.enroll(vec![1], public()).unwrap();
        let file = f.0.join("pairings.json");
        let original = fs::read(&file).unwrap();
        fs::write(f.0.join(".pending-interrupted"), b"{").unwrap();
        let second = f.open().unwrap();
        store
            .0
            .dir
            .exclusive(|| {
                assert_eq!(
                    second.attempt().enroll(vec![2], public()),
                    Err(Error::Storage)
                );
                Ok(())
            })
            .unwrap();
        assert!(original == fs::read(&file).unwrap());
        let backup = f.0.join("backup");
        fs::hard_link(&file, &backup).unwrap();
        assert!(f.open().is_err());
        fs::remove_file(&file).unwrap();
        symlink(&backup, &file).unwrap();
        assert!(f.open().is_err());
        fs::remove_file(&file).unwrap();
        fs::rename(&backup, &file).unwrap();
        let mut data: Signed = serde_json::from_slice(&original).unwrap();
        data.registry.records.clear();
        fs::write(&file, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(matches!(f.open(), Err(Error::Corrupt)));
    }
}
