//! What the instance calls report (`protocol/v1/lapis-sync.md` §5.2).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lapis_domain::{Dataset, RemoteEncryption, RemoteStatus};
use lapis_extensions::ExtensionError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Result;
use crate::engine::Inner;
use crate::remote_registry::RemoteInstance;

/// One sync instance: where it is, what it carries and how it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDto {
    pub remote_id: String,
    /// The `Remote` extension that serves it.
    pub extension_id: String,
    pub name: String,
    /// What a person chose. `identity` and `joinMailbox` are never listed: the engine adds
    /// them by its own rules.
    pub datasets: Vec<Dataset>,
    /// What the extension declares: `endToEnd` carries the private datasets.
    #[serde(default)]
    pub encryption: RemoteEncryption,
    /// Whether this instance carries the private datasets although its extension does not
    /// declare end-to-end encryption.
    #[serde(default)]
    pub sync_private_datasets: bool,
    /// What it is configured with, without its secrets.
    pub config: Value,
    /// JSON pointers of the secrets stored in the keychain; never their values.
    pub secrets_set: Vec<String>,
    /// False when the keychain could not be read (`secretsSet` is empty then).
    pub secret_store_available: bool,
    /// Memory only: what the sidecar last reported, or why there is no sidecar.
    pub status: RemoteStatus,
    /// When a pass last succeeded.
    pub last_sync_at: Option<DateTime<Utc>>,
}

impl RemoteDto {
    /// The instance as it is now. Blocking: it reads the keychain and the store.
    pub(crate) fn build(inner: &Inner, instance: &RemoteInstance) -> Result<Self> {
        let row = instance.row();
        let info = inner.manager.remote_info(&row.extension_id);
        let encryption = info
            .as_ref()
            .map_or_else(|_| instance.encryption(), |info| info.manifest.encryption);
        let schema = info.map(|info| info.manifest.instance_schema);
        let secrets = match &schema {
            Ok(schema) => inner
                .manager
                .instance_secrets(&row.extension_id, &row.remote_id, schema),
            Err(_) => Ok(BTreeMap::new()),
        };
        let (secrets_set, secret_store_available) = match secrets {
            Ok(found) => (found.into_keys().collect(), true),
            Err(ExtensionError::SecretStoreUnavailable(_)) => (Vec::new(), false),
            Err(other) => return Err(other.into()),
        };
        Ok(Self {
            status: inner.remotes.status_of(inner, instance),
            last_sync_at: inner.store.remote_state(&row.remote_id)?.last_ok_at,
            remote_id: row.remote_id,
            extension_id: row.extension_id,
            name: row.name,
            datasets: row.datasets,
            encryption,
            sync_private_datasets: row.sync_private_datasets,
            config: row.config,
            secrets_set,
            secret_store_available,
        })
    }
}
