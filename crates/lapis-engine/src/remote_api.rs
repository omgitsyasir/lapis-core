//! The sync instances as a host manages them (`protocol/v1/lapis-sync.md` §5.2).

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{Dataset, RemoteEncryption};
use lapis_extensions::remote_params;
use serde_json::Value;
use tokio::time::timeout;

use crate::engine::Inner;
use crate::remote_config::{check_datasets, check_name};
use crate::remote_dto::RemoteDto;
use crate::remote_edit::{add, update};
use crate::remote_open::{register_transport, stop_extension};
use crate::remote_registry::RemoteInstance;
use crate::remote_staging as staging;
use crate::sync_effects::blocking;
use crate::{EngineError, EngineEvent, LapisEngine, Result};

/// How long `forget` may take before an instance is removed anyway.
const FORGET_WAIT: Duration = Duration::from_secs(10);

fn find(inner: &Inner, remote_id: &str) -> Result<Arc<RemoteInstance>> {
    inner
        .remotes
        .instance(remote_id)
        .ok_or_else(|| EngineError::remote_not_found(remote_id))
}

async fn dto(inner: &Arc<Inner>, instance: Arc<RemoteInstance>) -> Result<RemoteDto> {
    blocking(inner, move |inner| RemoteDto::build(inner, &instance)).await
}

impl LapisEngine {
    /// Sets up an instance of `Remote` extension `extension_id` (any case) with `config`,
    /// which is checked against the extension's `instanceSchema`, and starts syncing with it.
    /// `name` defaults to the extension's name. Secret fields go to the keychain, never to
    /// records.db. Errors: `extension.notFound`; `sync.notARemote` (not a `Remote`, disabled,
    /// or all the instances `maxInstances` allows exist); `sync.invalidRemoteConfig`
    /// (`data.paths`: the schema's or the sidecar's verdict; nothing is kept);
    /// `extension.secretStoreUnavailable`; `extension.notRunning` (the process could not be
    /// started). A status of `authRequired` or `locked` is a normal result.
    pub async fn add_remote(
        &self,
        extension_id: &str,
        config: Value,
        name: Option<String>,
    ) -> Result<RemoteDto> {
        let id = extension_id.to_owned();
        self.run(|inner| async move { add(&inner, &id, config, name).await })
            .await
    }

    /// Replaces the config of instance `remote_id` and sends `configure` again. Secrets
    /// follow `set_extension_config`: a string sets, `null` clears, absent keeps. Errors:
    /// `sync.remoteNotFound`, `sync.invalidRemoteConfig` (the old config and secrets are
    /// kept), `extension.secretStoreUnavailable`.
    pub async fn update_remote(&self, remote_id: &str, config: Value) -> Result<RemoteDto> {
        let id = remote_id.to_owned();
        self.run(|inner| async move { update(&inner, &id, config).await })
            .await
    }

    /// Renames instance `remote_id`: 1 to 128 bytes after trimming, no control characters.
    /// Errors: `sync.remoteNotFound`, `sync.invalidRemoteConfig` (`/name`).
    pub async fn rename_remote(&self, remote_id: &str, name: &str) -> Result<RemoteDto> {
        let (id, name) = (remote_id.to_owned(), name.to_owned());
        self.run(|inner| async move {
            let instance = find(&inner, &id)?;
            let name = check_name(Some(&name), "")
                .map_err(|why| EngineError::invalid_remote_config(vec!["/name".to_owned()], why))?;
            let mut row = instance.row();
            row.name = name;
            row.updated_at = Utc::now();
            let stored = row.clone();
            blocking(&inner, move |inner| {
                Ok(inner
                    .store
                    .rename_remote(&stored.remote_id, &stored.name, stored.updated_at)?)
            })
            .await?;
            instance.set_row(row);
            // A transport carries its name; hosts see it in IPC notifications.
            if inner.sync.transport(&id).is_some() {
                register_transport(&inner, &instance);
            }
            inner.publish(EngineEvent::RemotesChanged);
            dto(&inner, instance).await
        })
        .await
    }

    /// Sets what instance `remote_id` carries: a non-empty subset of its extension's datasets.
    /// Errors: `sync.remoteNotFound`, `sync.invalidRemoteConfig` (`/datasets`).
    pub async fn set_remote_datasets(
        &self,
        remote_id: &str,
        datasets: Vec<Dataset>,
    ) -> Result<RemoteDto> {
        let id = remote_id.to_owned();
        self.run(|inner| async move {
            let instance = find(&inner, &id)?;
            let ext = instance.extension();
            let info = blocking(&inner, move |inner| Ok(inner.manager.remote_info(&ext)?)).await?;
            let datasets =
                check_datasets(&datasets, &info.manifest.datasets_or_all()).map_err(|why| {
                    EngineError::invalid_remote_config(vec!["/datasets".to_owned()], why)
                })?;
            let mut row = instance.row();
            // A dataset it did not carry before is pushed from the start; narrowing is not.
            let grows = datasets.iter().any(|d| !row.datasets.contains(d));
            row.datasets = datasets;
            row.updated_at = Utc::now();
            let stored = row.clone();
            blocking(&inner, move |inner| {
                let (id, at) = (&stored.remote_id, stored.updated_at);
                Ok(inner
                    .store
                    .set_remote_datasets(id, &stored.datasets, at, grows)?)
            })
            .await?;
            instance.set_row(row);
            inner.sync.wake(&id);
            inner.publish(EngineEvent::RemotesChanged);
            dto(&inner, instance).await
        })
        .await
    }

    /// Lets instance `remote_id` carry the private datasets (`identity`) although its extension
    /// does not declare end-to-end encryption, or stops that. Only for a remote the user
    /// trusts with them. A `perInstance` remote ignores it: such an instance carries them only
    /// while its status says `endToEnd`. Errors: `sync.remoteNotFound`. Since 0.1.0-beta.11.
    pub async fn set_remote_private_datasets(
        &self,
        remote_id: &str,
        on: bool,
    ) -> Result<RemoteDto> {
        let id = remote_id.to_owned();
        self.run(|inner| async move {
            let instance = find(&inner, &id)?;
            let mut row = instance.row();
            // Only an instance that did not carry `identity` yet starts it from the start.
            let carried = instance.datasets().contains(&Dataset::Identity);
            let ignored = instance.encryption() == RemoteEncryption::PerInstance;
            let grows = on && !carried && !ignored;
            let held = row.clone();
            row.sync_private_datasets = on;
            row.updated_at = Utc::now();
            let stored = row.clone();
            // In memory first, so a pass that pulls again from the start already carries them.
            instance.set_row(row);
            let written = blocking(&inner, move |inner| {
                let (id, at) = (&stored.remote_id, stored.updated_at);
                Ok(inner.store.set_remote_private_datasets(id, on, at, grows)?)
            })
            .await;
            if written.is_err() {
                instance.set_row(held);
            }
            written?;
            inner.sync.wake(&id);
            inner.publish(EngineEvent::RemotesChanged);
            dto(&inner, instance).await
        })
        .await
    }

    /// Every instance, oldest first, with its status. The status is the sidecar's own while
    /// its process runs; else `error` with `extension.disabled`, `extension.notRunning`,
    /// `extension.crashLoop` or `extension.protocolMismatch`.
    pub async fn remotes(&self) -> Result<Vec<RemoteDto>> {
        self.blocking(|inner| {
            let all = inner.remotes.instances();
            all.iter().map(|i| RemoteDto::build(inner, i)).collect()
        })
        .await
    }

    /// Removes instance `remote_id`: asks the sidecar to `forget` it (best effort, 10 s),
    /// stops syncing, deletes its row, state, secrets and staging files, and ends the
    /// extension's process when it was the last instance. What was synced stays. Errors:
    /// `sync.remoteNotFound`.
    pub async fn remove_remote(&self, remote_id: &str) -> Result<()> {
        let id = remote_id.to_owned();
        self.run(|inner| async move {
            let instance = find(&inner, &id)?;
            let ext = instance.extension();
            if let Some(daemon) = inner.remotes.daemon(&ext) {
                let ask = daemon.call("forget", remote_params(&id));
                let _ = timeout(FORGET_WAIT, ask).await;
            }
            inner.sync.unregister(&id);
            inner.remotes.drop_instance(&id);
            let (extension, remote) = (ext.clone(), id.clone());
            blocking(&inner, move |inner| {
                if let Ok(info) = inner.manager.remote_info(&extension) {
                    // A keychain that refuses leaves its entries; the row goes regardless.
                    let schema = info.manifest.instance_schema;
                    let _ = inner
                        .manager
                        .delete_instance_secrets(&extension, &remote, &schema);
                }
                inner.store.delete_remote(&remote)?;
                Ok(())
            })
            .await?;
            let root = staging::root(&inner, &ext, &id);
            let _ = crate::blocking_count::spawn(move || staging::remove(&root)).await;
            if inner.remotes.instances_of(&ext).is_empty() {
                stop_extension(&inner, &ext).await;
            }
            inner.publish(EngineEvent::RemotesChanged);
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
#[path = "remote_api_tests.rs"]
mod tests;
