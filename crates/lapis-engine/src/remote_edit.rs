//! Adding an instance and changing its config (`protocol/v1/lapis-sync.md` §5.2), the two
//! that talk to the sidecar and the keychain and so must be able to undo.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::SecretChange;
use lapis_extensions::{CallError, DaemonState, RemoteInfo};
use lapis_store::RemoteRow;
use serde_json::Value;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::engine::Inner;
use crate::remote_call::{Caller, ConfigureError, configure_instance, refresh_status};
use crate::remote_config::{check_instance, check_name};
use crate::remote_dto::RemoteDto;
use crate::remote_open::{register_transport, start_extension, stop_extension};
use crate::remote_registry::RemoteInstance;
use crate::remote_staging as staging;
use crate::sync_effects::blocking;
use crate::{EngineError, EngineEvent, Result};

/// How long a new process may take to become ready before an add gives up.
const START_WAIT: Duration = Duration::from_secs(120);

fn refused(paths: Vec<String>) -> EngineError {
    EngineError::invalid_remote_config(paths, "the config does not match the instance schema")
}

/// Waits for the freshly started process to be `Running`; any other end is `notRunning`.
async fn running(inner: &Arc<Inner>, extension_id: &str) -> Result<()> {
    let wait = async {
        loop {
            let state = inner.remotes.daemon(extension_id).map(|d| d.state());
            match state {
                Some(DaemonState::Running) => return Ok(()),
                Some(DaemonState::Starting) => sleep(Duration::from_millis(5)).await,
                _ => return Err(EngineError::not_running(extension_id)),
            }
        }
    };
    timeout(START_WAIT, wait)
        .await
        .unwrap_or_else(|_| Err(EngineError::not_running(extension_id)))
}

/// Puts the secrets of `changes` in the keychain; on a refusal, those already set are
/// undone (`before` is what was there).
pub(crate) async fn set_secrets(
    inner: &Arc<Inner>,
    extension_id: &str,
    remote_id: &str,
    changes: Vec<SecretChange>,
    before: std::collections::BTreeMap<String, String>,
) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let (id, remote, wanted) = (
        extension_id.to_owned(),
        remote_id.to_owned(),
        changes.clone(),
    );
    let done = blocking(inner, move |inner| {
        Ok(inner
            .manager
            .apply_instance_secrets(&id, &remote, &wanted)?)
    })
    .await;
    inner.remotes.forget_secrets(extension_id);
    if done.is_err() {
        restore_secrets(inner, extension_id, remote_id, &changes, before).await;
    }
    done
}

/// Puts each secret named in `changes` back to its value in `before` (cleared when absent).
pub(crate) async fn restore_secrets(
    inner: &Arc<Inner>,
    extension_id: &str,
    remote_id: &str,
    changes: &[SecretChange],
    before: std::collections::BTreeMap<String, String>,
) {
    let back: Vec<SecretChange> = changes
        .iter()
        .map(|(pointer, _)| (pointer.clone(), before.get(pointer).cloned()))
        .collect();
    let (id, remote) = (extension_id.to_owned(), remote_id.to_owned());
    // Nothing more can be done about a keychain that refuses twice.
    let _ = blocking(inner, move |inner| {
        Ok(inner.manager.apply_instance_secrets(&id, &remote, &back)?)
    })
    .await;
    inner.remotes.forget_secrets(extension_id);
}

pub(crate) async fn add(
    inner: &Arc<Inner>,
    extension_id: &str,
    config: Value,
    name: Option<String>,
) -> Result<RemoteDto> {
    let id = extension_id.to_owned();
    let (info, count) = blocking(inner, move |inner| {
        let info = inner.manager.remote_info(&id)?;
        let count = inner.store.remotes_of(&info.extension_id)?.len();
        Ok((info, count))
    })
    .await?;
    let ext = info.extension_id.clone();
    if !info.enabled {
        return Err(EngineError::not_a_remote(format!(
            "extension {ext} is disabled"
        )));
    }
    let full = info
        .manifest
        .max_instances
        .is_some_and(|max| count >= max as usize);
    if full {
        let why = format!("extension {ext} has all the instances it allows");
        return Err(EngineError::not_a_remote(why));
    }
    let name = check_name(name.as_deref(), &info.display_name)
        .map_err(|why| EngineError::invalid_remote_config(vec!["/name".to_owned()], why))?;
    let (stored, changes) =
        check_instance(&info.manifest.instance_schema, &config).map_err(refused)?;
    let now = Utc::now();
    let row = RemoteRow {
        remote_id: Uuid::new_v4().to_string(),
        extension_id: ext.clone(),
        name,
        datasets: info.manifest.datasets_or_all(),
        sync_private_datasets: false,
        config: stored,
        created_at: now,
        updated_at: now,
    };
    set_secrets(inner, &ext, &row.remote_id, changes, Default::default()).await?;
    let kept = row.clone();
    let inserted = blocking(inner, move |inner| Ok(inner.store.insert_remote(&kept)?)).await;
    let instance = Arc::new(RemoteInstance::new(row, info.manifest.blob_limit()));
    instance.set_encryption(info.manifest.encryption);
    let outcome = match inserted {
        Ok(()) => {
            inner.remotes.put_instance(Arc::clone(&instance));
            bring_up(inner, &info, &instance).await
        }
        Err(error) => Err(error),
    };
    if let Err(error) = outcome {
        undo(inner, &info, &instance).await;
        return Err(error);
    }
    inner.publish(EngineEvent::RemotesChanged);
    let (shown, now) = (Arc::clone(&instance), Arc::clone(inner));
    blocking(&now, move |inner| RemoteDto::build(inner, &shown)).await
}

/// Starts the process, or configures the new instance on the one that runs, then asks for
/// its status and registers it for sync.
async fn bring_up(
    inner: &Arc<Inner>,
    info: &RemoteInfo,
    instance: &Arc<RemoteInstance>,
) -> Result<()> {
    let ext = &info.extension_id;
    match inner.remotes.daemon(ext) {
        Some(daemon) => {
            let row = instance.row();
            match configure_instance(inner, ext, &row, &Caller::Daemon(&daemon)).await {
                Ok(()) => {
                    refresh_status(inner, instance, Caller::Daemon(&daemon)).await;
                }
                Err(ConfigureError::Invalid(paths)) => return Err(refused(paths)),
                Err(ConfigureError::Call(CallError::NotRunning | CallError::Timeout)) => {
                    return Err(EngineError::not_running(ext));
                }
                // The sidecar's other answers are the instance's status, not a failed add.
                Err(ConfigureError::Call(_)) => {}
                Err(ConfigureError::Local(error)) => return Err(error),
            }
        }
        None => {
            // The process configures every instance, this one included.
            start_extension(inner, ext)
                .await
                .map_err(|_| EngineError::not_running(ext))?;
            running(inner, ext).await?;
            if let Some(paths) = instance.take_invalid() {
                return Err(refused(paths));
            }
        }
    }
    register_transport(inner, instance);
    Ok(())
}

/// Takes a half-made instance away again: row, secrets, staging, and the process when it
/// was the only one.
async fn undo(inner: &Arc<Inner>, info: &RemoteInfo, instance: &RemoteInstance) {
    let (ext, id) = (info.extension_id.clone(), instance.remote_id());
    inner.sync.unregister(&id);
    inner.remotes.drop_instance(&id);
    let schema = info.manifest.instance_schema.clone();
    let (extension, remote) = (ext.clone(), id.clone());
    let _ = blocking(inner, move |inner| {
        inner.store.delete_remote(&remote)?;
        Ok(inner
            .manager
            .delete_instance_secrets(&extension, &remote, &schema)?)
    })
    .await;
    let root = staging::root(inner, &ext, &id);
    let _ = crate::blocking_count::spawn(move || staging::remove(&root)).await;
    if inner.remotes.instances_of(&ext).is_empty() {
        stop_extension(inner, &ext).await;
    }
}

pub(crate) async fn update(
    inner: &Arc<Inner>,
    remote_id: &str,
    config: Value,
) -> Result<RemoteDto> {
    let instance = inner
        .remotes
        .instance(remote_id)
        .ok_or_else(|| EngineError::remote_not_found(remote_id))?;
    let ext = instance.extension();
    let id = ext.clone();
    let info = blocking(inner, move |inner| Ok(inner.manager.remote_info(&id)?)).await?;
    let schema = info.manifest.instance_schema.clone();
    let (stored, changes) = check_instance(&schema, &config).map_err(refused)?;
    let (before, id, remote) = (schema.clone(), ext.clone(), remote_id.to_owned());
    let old = blocking(inner, move |inner| {
        Ok(inner.manager.instance_secrets(&id, &remote, &before)?)
    })
    .await?;
    set_secrets(inner, &ext, remote_id, changes.clone(), old.clone()).await?;

    let old_row = instance.row();
    let mut row = old_row.clone();
    row.config = stored;
    row.updated_at = Utc::now();
    let daemon = inner
        .remotes
        .daemon(&ext)
        .filter(|d| d.state() == DaemonState::Running);
    // What it said of its encryption was said of the old config.
    instance.forget_reported_encryption();
    if let Some(daemon) = &daemon {
        let caller = Caller::Daemon(daemon);
        if let Err(ConfigureError::Invalid(paths)) =
            configure_instance(inner, &ext, &row, &caller).await
        {
            restore_secrets(inner, &ext, remote_id, &changes, old).await;
            // Best effort: the sidecar goes back to what it had.
            let _ = configure_instance(inner, &ext, &old_row, &caller).await;
            return Err(refused(paths));
        }
    }
    let (stored_row, at) = (row.clone(), row.updated_at);
    blocking(inner, move |inner| {
        Ok(inner
            .store
            .update_remote_config(&stored_row.remote_id, &stored_row.config, at)?)
    })
    .await?;
    instance.set_row(row);
    if let Some(daemon) = &daemon {
        refresh_status(inner, &instance, Caller::Daemon(daemon)).await;
    }
    inner.sync.wake(&instance.remote_id());
    inner.publish(EngineEvent::RemotesChanged);
    let shown = Arc::clone(&instance);
    blocking(inner, move |inner| RemoteDto::build(inner, &shown)).await
}
