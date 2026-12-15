//! Where extension secrets are kept: a [`SecretStore`] is the OS keychain in a real engine
//! ([`KeyringSecretStore`](crate::KeyringSecretStore)) and [`MemorySecretStore`] in tests.
//! Nothing ever falls back to a file or to plaintext.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A keychain of `(service, account) -> secret` entries. Every call blocks.
pub trait SecretStore: Send + Sync + fmt::Debug {
    /// The secret of an entry; `None` when there is none.
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError>;
    /// Creates or replaces an entry.
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), SecretStoreError>;
    /// Removes an entry; a missing one is `Ok`.
    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError>;
    /// The accounts of `service`; `None` when the store can't enumerate them.
    fn list(&self, _service: &str) -> Result<Option<Vec<String>>, SecretStoreError> {
        Ok(None)
    }
}

/// Why the keychain couldn't be used. The message never holds a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretStoreError {
    #[error("the system keychain is unavailable: {0}")]
    Unavailable(String),
}

/// `(service, account) -> secret`.
type Entries = BTreeMap<(String, String), String>;

/// Secrets in memory, for tests and hosts without a keychain of their own. They are gone
/// when it is dropped.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<Entries>,
    unavailable: AtomicBool,
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The entries are secrets.
        f.debug_struct("MemorySecretStore").finish_non_exhaustive()
    }
}

impl MemorySecretStore {
    /// While `true`, every call fails with [`SecretStoreError::Unavailable`], like a
    /// keychain that is locked or missing.
    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    fn entries(&self) -> Result<MutexGuard<'_, Entries>, SecretStoreError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(SecretStoreError::Unavailable("turned off".into()));
        }
        // Every change is a single insert or remove, so a panic leaves it usable.
        Ok(self.entries.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        let key = (service.to_owned(), account.to_owned());
        Ok(self.entries()?.get(&key).cloned())
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), SecretStoreError> {
        let key = (service.to_owned(), account.to_owned());
        self.entries()?.insert(key, secret.to_owned());
        Ok(())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        let key = (service.to_owned(), account.to_owned());
        self.entries()?.remove(&key);
        Ok(())
    }

    fn list(&self, service: &str) -> Result<Option<Vec<String>>, SecretStoreError> {
        let entries = self.entries()?;
        let accounts = entries.keys().filter(|(s, _)| s == service);
        Ok(Some(accounts.map(|(_, account)| account.clone()).collect()))
    }
}

/// The default of an [`ExtensionManager`](crate::ExtensionManager) that was given none:
/// every call fails, so a secret is never kept anywhere it shouldn't be.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NoSecretStore;

impl NoSecretStore {
    fn refuse<T>() -> Result<T, SecretStoreError> {
        Err(SecretStoreError::Unavailable(
            "no keychain was configured".into(),
        ))
    }
}

impl SecretStore for NoSecretStore {
    fn get(&self, _: &str, _: &str) -> Result<Option<String>, SecretStoreError> {
        Self::refuse()
    }

    fn set(&self, _: &str, _: &str, _: &str) -> Result<(), SecretStoreError> {
        Self::refuse()
    }

    fn delete(&self, _: &str, _: &str) -> Result<(), SecretStoreError> {
        Self::refuse()
    }

    fn list(&self, _: &str) -> Result<Option<Vec<String>>, SecretStoreError> {
        Self::refuse()
    }
}

#[cfg(test)]
#[path = "secret_store_tests.rs"]
mod tests;
