//! Geheimnisse (Refresh-Tokens, Zugangsschlüssel) – standardmäßig im Schlüsselbund des Betriebssystems
//! (Windows Credential Manager, macOS Keychain, Secret Service unter Linux).
//!
//! `VIBE_GAMES_SECRETS=file` legt sie stattdessen unverschlüsselt in `<Datenordner>/secrets.json` ab
//! (nur für Tests/CI ohne Schlüsselbund), `memory` hält sie nur im Speicher.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::error::{Error, Result};
use crate::store;

pub const ENV_SECRETS: &str = "VIBE_GAMES_SECRETS";
const SERVICE: &str = "eu.vibecraft.games";

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>>;
    fn set(&self, key: &str, value: &str) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
}

/// OS-Schlüsselbund über die `keyring`-Crate.
pub struct KeyringStore;

fn keyring_err(e: keyring::Error) -> Error {
    Error::new("keyring", format!("Schlüsselbund nicht verfügbar: {e}"))
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        let entry = keyring::Entry::new(SERVICE, key).map_err(keyring_err)?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keyring_err(e)),
        }
    }
    fn set(&self, key: &str, value: &str) -> Result<()> {
        let entry = keyring::Entry::new(SERVICE, key).map_err(keyring_err)?;
        entry.set_password(value).map_err(keyring_err)
    }
    fn delete(&self, key: &str) -> Result<()> {
        let entry = keyring::Entry::new(SERVICE, key).map_err(keyring_err)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(keyring_err(e)),
        }
    }
}

/// Nur im Speicher (Tests).
#[derive(Default)]
pub struct MemoryStore(Mutex<BTreeMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.0.lock().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.0.lock().insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<()> {
        self.0.lock().remove(key);
        Ok(())
    }
}

/// Unverschlüsselte JSON-Datei (nur Tests/CI).
pub struct FileStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FileStore {
    pub fn new(path: PathBuf) -> Self {
        FileStore {
            path,
            lock: Mutex::new(()),
        }
    }
    fn load(&self) -> BTreeMap<String, String> {
        store::read_json(&self.path)
            .ok()
            .flatten()
            .unwrap_or_default()
    }
}

impl SecretStore for FileStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        let _g = self.lock.lock();
        Ok(self.load().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<()> {
        let _g = self.lock.lock();
        let mut m = self.load();
        m.insert(key.into(), value.into());
        store::write_json_atomic(&self.path, &m)
    }
    fn delete(&self, key: &str) -> Result<()> {
        let _g = self.lock.lock();
        let mut m = self.load();
        if m.remove(key).is_some() {
            store::write_json_atomic(&self.path, &m)?;
        }
        Ok(())
    }
}

/// Wählt den Speicher anhand von `VIBE_GAMES_SECRETS`.
pub fn from_env(secrets_file: PathBuf) -> Arc<dyn SecretStore> {
    match std::env::var(ENV_SECRETS).unwrap_or_default().as_str() {
        "file" => {
            tracing::warn!(
                "Geheimnisse werden unverschlüsselt in {} gespeichert",
                secrets_file.display()
            );
            Arc::new(FileStore::new(secrets_file))
        }
        "memory" => Arc::new(MemoryStore::default()),
        _ => Arc::new(KeyringStore),
    }
}

/// Schlüssel eines Geheimnisses: `<installId>|<Basis-URL>|<art>`.
pub fn secret_key(install_id: &str, base: &url::Url, kind: &str) -> String {
    format!("{install_id}|{}|{kind}", base.as_str())
}
