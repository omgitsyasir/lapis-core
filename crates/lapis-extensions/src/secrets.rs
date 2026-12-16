//! Each extension's secrets: its `format: "secret"` config values, kept only in the
//! [`SecretStore`] under service `lapis-extension/<lowercased id>`, one account per JSON
//! pointer (like `/webApiKey`). The store is called only for a schema that declares a
//! secret, or when uninstalling an extension that has stored one. Each account stored is
//! recorded (the pointer only) in the `extension_secrets` table, because a keychain can't
//! always list them.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::PoisonError;

use lapis_domain::{SecretChange, secret_pointers};
use serde_json::{Map, Value};

use crate::{ExtensionError, ExtensionManager, Result, SecretStoreError};

/// The variable that holds a sidecar's or companion's secrets: a JSON object of pointer to
/// value, set only when at least one secret is stored.
pub const SECRETS_VARIABLE: &str = "LAPIS_EXTENSION_SECRETS";
/// The code of what is said when the keychain can't be used.
pub const SECRET_STORE_UNAVAILABLE: &str = "extension.secretStoreUnavailable";

/// Where an [`ExtensionManager`] reports what it went on without.
pub trait ExtensionNotices: Send + Sync + fmt::Debug {
    /// A warning about extension `extension_id`, with a code like
    /// [`SECRET_STORE_UNAVAILABLE`]. Blocking.
    fn warn(&self, extension_id: &str, code: &str, message: &str);
}

/// The keychain service of extension `id`.
pub(crate) fn service(id: &str) -> String {
    format!("lapis-extension/{}", id.to_lowercase())
}

impl ExtensionManager {
    /// The stored secrets of the recorded extension `id`, by pointer. Without a schema or
    /// a secret field in it the store isn't called.
    pub(crate) fn stored_secrets(
        &self,
        id: &str,
        schema: Option<&Value>,
    ) -> Result<BTreeMap<String, String>> {
        let pointers = schema.map(secret_pointers).unwrap_or_default();
        let service = service(id);
        let mut found = BTreeMap::new();
        for pointer in pointers {
            if let Some(secret) = self.secrets.get(&service, &pointer).map_err(refused)? {
                found.insert(pointer, secret);
            }
        }
        Ok(found)
    }

    /// The value of [`SECRETS_VARIABLE`] for a start of extension `id`: `None` when nothing
    /// is stored. A keychain that can't be used is no reason not to start: then it is
    /// `None` too, and a warning is written once per engine run.
    pub(crate) fn start_secrets(&self, id: &str) -> Result<Option<String>> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        match self.stored_secrets(&record.id, schema.as_ref()) {
            Ok(secrets) if secrets.is_empty() => Ok(None),
            Ok(secrets) => {
                let object: Map<String, Value> = secrets
                    .into_iter()
                    .map(|(pointer, secret)| (pointer, Value::String(secret)))
                    .collect();
                Ok(Some(Value::Object(object).to_string()))
            }
            Err(ExtensionError::SecretStoreUnavailable(reason)) => {
                let message = format!("{}: started without its secrets: {reason}", record.id);
                self.warn_secrets(&record.id, &message, true);
                Ok(None)
            }
            Err(other) => Err(other),
        }
    }

    /// Sets or clears each secret of the recorded extension `id`, recording the pointer of
    /// each one set and forgetting that of each one cleared.
    pub(crate) fn apply_secrets(&self, id: &str, changes: &[SecretChange]) -> Result<()> {
        let service = service(id);
        for (pointer, change) in changes {
            match change {
                Some(secret) => {
                    self.secrets
                        .set(&service, pointer, secret)
                        .map_err(refused)?;
                    self.store.record_secret_pointer(id, pointer)?;
                }
                None => {
                    self.secrets.delete(&service, pointer).map_err(refused)?;
                    self.store.forget_secret_pointer(id, pointer)?;
                }
            }
        }
        Ok(())
    }

    /// Deletes every secret extension `id` ever stored: those at `pointers` (its current
    /// schema's), those recorded, and any other the store lists for it. With no pointer
    /// from the schema and none recorded the store isn't called. The records go only once
    /// every delete has succeeded.
    pub(crate) fn delete_secrets(&self, id: &str, mut pointers: Vec<String>) -> Result<()> {
        let recorded = self.store.secret_pointers(id)?;
        if pointers.is_empty() && recorded.is_empty() {
            return Ok(());
        }
        pointers.extend(recorded);
        let service = service(id);
        if let Some(listed) = self.secrets.list(&service).map_err(refused)? {
            pointers.extend(listed);
        }
        pointers.sort();
        pointers.dedup();
        for pointer in pointers {
            self.secrets.delete(&service, &pointer).map_err(refused)?;
        }
        self.store.forget_secret_pointers(id)?;
        Ok(())
    }

    /// Writes a keychain warning about `id`; with `once`, only the first for `id` of this
    /// manager (one engine run).
    pub(crate) fn warn_secrets(&self, id: &str, message: &str, once: bool) {
        if once {
            let mut warned = self.warned.lock().unwrap_or_else(PoisonError::into_inner);
            if !warned.insert(id.to_lowercase()) {
                return;
            }
        }
        if let Some(notices) = self.notices.get() {
            notices.warn(id, SECRET_STORE_UNAVAILABLE, message);
        }
    }
}

/// A keychain error as the manager reports it.
pub(crate) fn refused(error: SecretStoreError) -> ExtensionError {
    let SecretStoreError::Unavailable(reason) = error;
    ExtensionError::SecretStoreUnavailable(reason)
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
