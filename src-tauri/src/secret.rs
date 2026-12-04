//! Where the API key lives: Windows Credential Manager (via `keyring`), not `config.json`.

#[cfg(test)]
use crate::sync::LockExt;
#[cfg(test)]
use std::sync::Mutex;

/// Storage for one secret (the API key).
pub trait SecretStore: Send + Sync {
    /// `Ok(None)` when nothing is stored.
    fn get(&self) -> Result<Option<String>, String>;
    /// Stores `value`; an empty value removes the secret.
    fn set(&self, value: &str) -> Result<(), String>;
}

#[cfg_attr(test, allow(dead_code))]
/// The OS credential store. `user` names the entry — the data folder, so the
/// installed app and a portable copy keep separate keys.
pub struct KeyringSecret {
    entry: Result<keyring::Entry, String>,
}

#[cfg_attr(test, allow(dead_code))]
impl KeyringSecret {
    pub fn new(user: &str) -> Self {
        Self { entry: keyring::Entry::new("lLLM", user).map_err(|e| e.to_string()) }
    }
}

impl SecretStore for KeyringSecret {
    fn get(&self) -> Result<Option<String>, String> {
        let entry = self.entry.as_ref().map_err(Clone::clone)?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, value: &str) -> Result<(), String> {
        let entry = self.entry.as_ref().map_err(Clone::clone)?;
        if value.is_empty() {
            return match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        entry.set_password(value).map_err(|e| e.to_string())
    }
}

/// In-memory store (tests); `broken` simulates an unavailable credential store.
#[cfg(test)]
#[derive(Default)]
pub struct MemorySecret {
    value: Mutex<Option<String>>,
    pub broken: bool,
}

#[cfg(test)]
impl MemorySecret {
    pub fn broken() -> Self {
        Self { value: Mutex::new(None), broken: true }
    }
}

#[cfg(test)]
impl SecretStore for MemorySecret {
    fn get(&self) -> Result<Option<String>, String> {
        if self.broken {
            return Err("credential store unavailable".into());
        }
        Ok(self.value.lock_ok().clone())
    }

    fn set(&self, value: &str) -> Result<(), String> {
        if self.broken {
            return Err("credential store unavailable".into());
        }
        *self.value.lock_ok() = (!value.is_empty()).then(|| value.to_string());
        Ok(())
    }
}

impl<T: SecretStore + ?Sized> SecretStore for std::sync::Arc<T> {
    fn get(&self) -> Result<Option<String>, String> {
        (**self).get()
    }
    fn set(&self, value: &str) -> Result<(), String> {
        (**self).set(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real OS credential store: writes, reads and removes a throwaway entry.
    /// `cargo test keyring_round_trip -- --ignored`
    #[test]
    #[ignore]
    fn keyring_round_trip() {
        let s = KeyringSecret::new("lllm-selftest");
        s.set("wartość-testowa").unwrap();
        assert_eq!(s.get().unwrap().as_deref(), Some("wartość-testowa"));
        s.set("").unwrap();
        assert_eq!(s.get().unwrap(), None);
    }
}
