//! The secrets of sync instances (`protocol/v1/lapis-sync.md` §6.7): the `format: "secret"`
//! values of a `Remote` extension's `instanceSchema`, kept only in the [`SecretStore`] under
//! the extension's service (`lapis-extension/<lowercased id>`), one account per instance and
//! JSON pointer: `/remotes/<remoteId><pointer>`. Each account stored is recorded in the same
//! table as the extension's own, so uninstalling the extension removes them too.
//!
//! [`SecretStore`]: crate::SecretStore

use std::collections::BTreeMap;

use lapis_domain::{SecretChange, secret_pointers};
use serde_json::Value;

use crate::secrets::{refused, service};
use crate::{ExtensionManager, Result};

/// The keychain account of `pointer` (relative to the instance) of instance `remote_id`.
fn account(remote_id: &str, pointer: &str) -> String {
    format!("{}{pointer}", account_prefix(remote_id))
}

/// What every account of instance `remote_id` starts with.
fn account_prefix(remote_id: &str) -> String {
    format!("/remotes/{remote_id}")
}

impl ExtensionManager {
    /// The stored values of the extension's own secrets (not those of its instances), for
    /// hiding them. Blocking.
    pub fn extension_secret_values(&self, id: &str) -> Result<Vec<String>> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        let found = self.stored_secrets(&record.id, schema.as_ref())?;
        Ok(found.into_values().collect())
    }

    /// The stored secrets of instance `remote_id` of extension `id`, by pointer. The store
    /// is called only when `schema` declares a secret.
    pub fn instance_secrets(
        &self,
        id: &str,
        remote_id: &str,
        schema: &Value,
    ) -> Result<BTreeMap<String, String>> {
        let service = service(id);
        let mut found = BTreeMap::new();
        for pointer in secret_pointers(schema) {
            let stored = self
                .secrets
                .get(&service, &account(remote_id, &pointer))
                .map_err(refused)?;
            if let Some(secret) = stored {
                found.insert(pointer, secret);
            }
        }
        Ok(found)
    }

    /// Sets (`Some`) or clears (`None`) each secret of instance `remote_id`; one absent from
    /// `changes` keeps its value. Each account set is recorded, each one cleared forgotten.
    pub fn apply_instance_secrets(
        &self,
        id: &str,
        remote_id: &str,
        changes: &[SecretChange],
    ) -> Result<()> {
        let id = self.recorded_or_given(id);
        let service = service(&id);
        for (pointer, change) in changes {
            let account = account(remote_id, pointer);
            match change {
                Some(secret) => {
                    self.secrets
                        .set(&service, &account, secret)
                        .map_err(refused)?;
                    self.store.record_secret_pointer(&id, &account)?;
                }
                None => {
                    self.secrets.delete(&service, &account).map_err(refused)?;
                    self.store.forget_secret_pointer(&id, &account)?;
                }
            }
        }
        Ok(())
    }

    /// Deletes every secret of instance `remote_id`: those at the schema's pointers, those
    /// recorded under it, and any other the store lists. With no pointer from the schema and
    /// none recorded the store isn't called. Records go only as each delete succeeds.
    pub fn delete_instance_secrets(&self, id: &str, remote_id: &str, schema: &Value) -> Result<()> {
        let id = self.recorded_or_given(id);
        let prefix = format!("{}/", account_prefix(remote_id));
        let mut accounts: Vec<String> = secret_pointers(schema)
            .iter()
            .map(|pointer| account(remote_id, pointer))
            .collect();
        let recorded = self.store.secret_pointers(&id)?;
        accounts.extend(recorded.into_iter().filter(|a| a.starts_with(&prefix)));
        if accounts.is_empty() {
            return Ok(());
        }
        let service = service(&id);
        if let Some(listed) = self.secrets.list(&service).map_err(refused)? {
            accounts.extend(listed.into_iter().filter(|a| a.starts_with(&prefix)));
        }
        accounts.sort();
        accounts.dedup();
        for account in accounts {
            self.secrets.delete(&service, &account).map_err(refused)?;
            self.store.forget_secret_pointer(&id, &account)?;
        }
        Ok(())
    }

    /// `id` as recorded, or as given when there is no record.
    fn recorded_or_given(&self, id: &str) -> String {
        self.record(id)
            .map_or_else(|_| id.to_owned(), |record| record.id)
    }
}

#[cfg(test)]
#[path = "remote_secrets_tests.rs"]
mod tests;
