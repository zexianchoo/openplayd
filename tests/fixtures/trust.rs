//! Fresh synthetic provider identities, never Keychain, systemd or a real home.
use openplayd::auth::trust::{Credentials, Error as TrustError, Keys};
use std::{fs, path::PathBuf, sync::Mutex};
#[derive(Default)]
pub struct Vault(Mutex<Option<(String, Keys)>>);

impl Credentials for Vault {
    fn provision(&self, reference: &str) -> Result<Keys, TrustError> {
        let keys = Keys::generate();
        let mut vault = self.0.lock().unwrap();
        assert!(vault.is_none(), "never replace an identity");
        *vault = Some((reference.to_owned(), keys.clone()));
        Ok(keys)
    }
    fn load(&self, reference: &str) -> Result<Keys, TrustError> {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(id, _)| id == reference)
            .map(|(_, keys)| keys.clone())
            .ok_or(TrustError::Credentials)
    }
}

pub struct Private(pub PathBuf);
impl Private {
    pub fn new() -> Self {
        let name = openplayd::auth::native::Pairing::new(std::time::Duration::from_secs(60))
            .identifier()
            .to_owned();
        Self(std::env::temp_dir().canonicalize().unwrap().join(name))
    }
}
impl Drop for Private {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
