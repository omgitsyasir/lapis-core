//! The keychain entry of one data directory. The keychain is shared by every install of an OS
//! user, so the user key is kept under an account that names this device's id, which is the
//! data directory's own. 0.1.0-beta.11 used one fixed account: a data directory still reads
//! it when its own records name the key in it, and never writes it. Since 0.1.0-beta.12.

use std::fmt;
use std::sync::Arc;

use lapis_domain::{OpKind, UserId};
use lapis_extensions::{SecretStore, SecretStoreError};
use lapis_store::{Store, StoreError};
use zeroize::Zeroizing;

use super::keys::{SERVICE, USER_KEY_ACCOUNT, USER_KEY_NEXT_ACCOUNT, key_from_text};

/// Whether the records of `store` name `user`: its `userKey`, or a certificate under it.
pub(crate) fn records_name(store: &Store, user: &UserId) -> Result<bool, StoreError> {
    let keys = store.identity_all_versions(OpKind::UserKey)?;
    if keys.iter().any(|row| row.entity == user.as_str()) {
        return Ok(true);
    }
    let prefix = format!("{user}/");
    let certificates = store.identity_all_versions(OpKind::DeviceCertificate)?;
    Ok(certificates
        .iter()
        .any(|row| row.entity.starts_with(&prefix)))
}

/// Whether `store` holds any record of an identity of this data directory.
pub(crate) fn has_records(store: &Store) -> Result<bool, StoreError> {
    Ok(!store.identity_all_versions(OpKind::UserKey)?.is_empty()
        || !store
            .identity_all_versions(OpKind::DeviceCertificate)?
            .is_empty())
}

/// The keychain as one data directory sees it.
pub(crate) struct DirSecrets {
    keychain: Arc<dyn SecretStore>,
    store: Arc<Store>,
    device_id: String,
}

// By hand: nothing of the keychain's contents may ever appear in a log.
impl fmt::Debug for DirSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DirSecrets").finish_non_exhaustive()
    }
}

impl DirSecrets {
    pub(crate) fn new(
        keychain: Arc<dyn SecretStore>,
        store: Arc<Store>,
        device_id: String,
    ) -> Self {
        Self {
            keychain,
            store,
            device_id,
        }
    }

    /// The account of this data directory for `account`; `None` for one that is not a key.
    fn own(&self, service: &str, account: &str) -> Option<String> {
        let keys = [USER_KEY_ACCOUNT, USER_KEY_NEXT_ACCOUNT];
        (service == SERVICE && keys.contains(&account))
            .then(|| format!("{account}/{}", self.device_id))
    }

    /// The key 0.1.0-beta.11 left under the fixed `account`, when it is this directory's.
    fn released(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        let Some(text) = self.keychain.get(service, account)? else {
            return Ok(None);
        };
        let text = Zeroizing::new(text);
        let Some(key) = key_from_text(&text) else {
            return Ok(None);
        };
        let named = records_name(&self.store, &key.user_id())
            .map_err(|error| SecretStoreError::Unavailable(error.to_string()))?;
        Ok(named.then(|| text.to_string()))
    }
}

impl SecretStore for DirSecrets {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        let Some(own) = self.own(service, account) else {
            return self.keychain.get(service, account);
        };
        match self.keychain.get(service, &own)? {
            Some(found) => Ok(Some(found)),
            None => self.released(service, account),
        }
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), SecretStoreError> {
        let own = self.own(service, account);
        let account = own.as_deref().unwrap_or(account);
        self.keychain.set(service, account, secret)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        let Some(own) = self.own(service, account) else {
            return self.keychain.delete(service, account);
        };
        self.keychain.delete(service, &own)?;
        // A promoted rotation key is dropped from the released entry too, when it is ours.
        if account == USER_KEY_NEXT_ACCOUNT && self.released(service, account)?.is_some() {
            self.keychain.delete(service, account)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "key_entry_tests.rs"]
mod tests;
