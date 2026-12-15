//! The OS keychain as a [`SecretStore`]: Windows Credential Manager, the macOS Keychain or
//! the Linux Secret Service (through `keyring`'s `v1` stores).

use keyring::{Entry, Error};

use crate::{SecretStore, SecretStoreError};

/// The system keychain. Making one touches nothing; the keychain is opened on first use, on
/// whichever blocking thread that is.
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyringSecretStore;

impl SecretStore for KeyringSecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        match entry(service, account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(error) => missing(error).map(|()| None),
        }
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), SecretStoreError> {
        entry(service, account)?
            .set_password(secret)
            .map_err(unavailable)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        match entry(service, account)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(error) => missing(error),
        }
    }
}

fn entry(service: &str, account: &str) -> Result<Entry, SecretStoreError> {
    if let Err(error) = Entry::store_status() {
        return Err(unavailable_ref(error));
    }
    Entry::new(service, account).map_err(unavailable)
}

/// `Ok` when the entry just isn't there; every other error means the keychain can't be used.
pub(crate) fn missing(error: Error) -> Result<(), SecretStoreError> {
    match error {
        Error::NoEntry => Ok(()),
        other => Err(unavailable(other)),
    }
}

/// Any keychain error. Its text names the failure, never a secret.
pub(crate) fn unavailable(error: Error) -> SecretStoreError {
    unavailable_ref(&error)
}

fn unavailable_ref(error: &Error) -> SecretStoreError {
    SecretStoreError::Unavailable(error.to_string())
}
