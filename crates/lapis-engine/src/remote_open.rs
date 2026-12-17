//! Starting and stopping the processes of `Remote` extensions as the engine opens, closes
//! and its extensions change (`protocol/v1/lapis-sync.md` §6.2).

use std::sync::Arc;

use lapis_extensions::{DaemonKind, DaemonState, SidecarDaemon};
use tokio::task::JoinSet;

use crate::engine::Inner;
use crate::remote_registry::{RemoteInstance, key};
use crate::remote_staging as staging;
use crate::remote_start::RemoteHooks;
use crate::remote_transport::RemoteTransport;
use crate::sync_effects::blocking;
use crate::{EngineError, EngineEvent, Result};

/// Loads every stored instance and starts the process of each extension that has some and
/// may run now. Nothing here fails the open: what could not start shows in the statuses.
pub(crate) async fn load_all(inner: &Arc<Inner>) {
    // What sidecars hear as `language`. A setting that can't be read leaves it absent.
    let language = blocking(inner, |inner| {
        Ok(inner.store.setting(&lapis_domain::host_language_key())?)
    })
    .await;
    inner
        .remotes
        .host_params
        .set_language(language.ok().flatten());
    let rows = blocking(inner, |inner| Ok(inner.store.remotes()?)).await;
    let Ok(rows) = rows else {
        return;
    };
    for row in rows {
        let id = row.extension_id.clone();
        let limit = blocking(inner, move |inner| Ok(inner.manager.remote_info(&id)?)).await;
        let limit = limit.map_or(lapis_domain::MAX_REMOTE_BLOB_BYTES, |i| {
            i.manifest.blob_limit()
        });
        inner
            .remotes
            .put_instance(Arc::new(RemoteInstance::new(row, limit)));
    }
    let mut extensions: Vec<String> = inner
        .remotes
        .instances()
        .iter()
        .map(|i| i.extension())
        .collect();
    extensions.sort_by_key(|id| key(id));
    extensions.dedup_by_key(|id| key(id));
    for extension in extensions {
        // A refusal is the extension being unusable now; `reload` or enabling tries again.
        let _ = start_extension(inner, &extension).await;
    }
    // Before the processes, so that they are caught up on the runs there are.
    crate::service_feed_pump::start(inner).await;
    crate::services::start_at_open(inner).await;
}

/// Registers a transport for each instance of the extension (replacing any).
pub(crate) fn register_transports(inner: &Arc<Inner>, extension_id: &str) {
    for instance in inner.remotes.instances_of(extension_id) {
        register_transport(inner, &instance);
    }
}

pub(crate) fn register_transport(inner: &Arc<Inner>, instance: &RemoteInstance) {
    let transport = RemoteTransport::new(inner, &instance.remote_id(), &instance.name());
    inner.sync.register(Arc::new(transport));
}

/// Starts the extension's process when it has an instance and may run; one that failed is
/// started again (its exits are forgotten). Fails when it may not run now.
pub(crate) async fn start_extension(inner: &Arc<Inner>, extension_id: &str) -> Result<()> {
    if inner.remotes.instances_of(extension_id).is_empty() {
        return Ok(());
    }
    start_process(inner, extension_id).await.map(drop)
}

/// The process of a `Remote` extension for an `extension_call`: started when none runs, even
/// with no instance. It then runs until the extension is disabled, uninstalled or updated,
/// its last instance is removed, or the engine closes.
pub(crate) async fn ensure_running(
    inner: &Arc<Inner>,
    extension_id: &str,
) -> Result<Arc<SidecarDaemon>> {
    let _gate = inner.services.start_gate.lock().await;
    start_process(inner, extension_id).await
}

async fn start_process(inner: &Arc<Inner>, extension_id: &str) -> Result<Arc<SidecarDaemon>> {
    if inner.closing.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(EngineError::shutting_down());
    }
    let instances = inner.remotes.instances_of(extension_id);
    if let Some(daemon) = inner.remotes.daemon(extension_id) {
        if matches!(daemon.state(), DaemonState::Failed | DaemonState::Stopped) {
            daemon.restart();
        }
        register_transports(inner, extension_id);
        return Ok(daemon);
    }
    let id = extension_id.to_owned();
    let info = blocking(inner, move |inner| {
        let info = inner.manager.remote_info(&id)?;
        let connectivity = inner.connectivity.borrow().clone();
        inner.manager.daemon_target(&id, &connectivity)?;
        Ok(info)
    })
    .await?;
    for instance in &instances {
        instance.set_blob_limit(info.manifest.blob_limit());
        instance.set_encryption(info.manifest.encryption);
    }
    let hooks = Arc::new(RemoteHooks::new(inner, &info.extension_id));
    let kind = DaemonKind::Remote;
    let daemon = SidecarDaemon::start(Arc::clone(&inner.sidecars), &info.extension_id, kind, hooks);
    let daemon = Arc::new(daemon);
    inner
        .remotes
        .set_daemon(&info.extension_id, Arc::clone(&daemon));
    register_transports(inner, &info.extension_id);
    inner.publish(EngineEvent::RemotesChanged);
    Ok(daemon)
}

/// Stops syncing with the extension's instances and ends its process (`shutdown`, then a
/// kill after 10 s). Their statuses say why from then on.
pub(crate) async fn stop_extension(inner: &Arc<Inner>, extension_id: &str) {
    for instance in inner.remotes.instances_of(extension_id) {
        inner.sync.unregister(&instance.remote_id());
    }
    if let Some(daemon) = inner.remotes.take_daemon(extension_id) {
        daemon.stop().await;
        inner.remotes.set_failure(extension_id, None);
        inner.publish(EngineEvent::RemotesChanged);
    }
}

/// Starts the process over after a change of the extension's config or secrets, when one runs.
pub(crate) async fn restart_if_running(inner: &Arc<Inner>, extension_id: &str) {
    if let Some(daemon) = inner.remotes.daemon(extension_id) {
        daemon.restart();
    }
}

/// Brings the processes in line with what the extensions can do now, after a reload: those
/// no longer usable stop, those newly usable start.
pub(crate) async fn after_reload(inner: &Arc<Inner>) {
    let mut extensions: Vec<String> = inner
        .remotes
        .instances()
        .iter()
        .map(|i| i.extension())
        .collect();
    extensions.sort_by_key(|id| key(id));
    extensions.dedup_by_key(|id| key(id));
    for extension in extensions {
        let usable = {
            let id = extension.clone();
            blocking(inner, move |inner| {
                let connectivity = inner.connectivity.borrow().clone();
                Ok(inner.manager.daemon_target(&id, &connectivity)?)
            })
            .await
            .is_ok()
        };
        match (usable, inner.remotes.daemon(&extension).is_some()) {
            (true, false) => drop(start_extension(inner, &extension).await),
            (false, true) => stop_extension(inner, &extension).await,
            _ => {}
        }
    }
}

/// Removes every instance of the extension: row, state, unpushable list, staging. Its
/// secrets go with the package. Blocking on the store.
pub(crate) async fn remove_instances(inner: &Arc<Inner>, extension_id: &str) -> Result<()> {
    stop_extension(inner, extension_id).await;
    let instances = inner.remotes.instances_of(extension_id);
    for instance in instances {
        let (id, extension) = (instance.remote_id(), instance.extension());
        inner.remotes.drop_instance(&id);
        let root = staging::root(inner, &extension, &id);
        let ids = id.clone();
        blocking(inner, move |inner| Ok(inner.store.delete_remote(&ids)?)).await?;
        let _ = crate::blocking_count::spawn(move || staging::remove(&root)).await;
    }
    inner.publish(EngineEvent::RemotesChanged);
    Ok(())
}

/// Ends every process, in parallel, before the engine closes; calls in flight fail.
pub(crate) async fn stop_all(inner: &Arc<Inner>) {
    let mut stopping = JoinSet::new();
    for daemon in inner.remotes.take_daemons() {
        stopping.spawn(async move { daemon.stop().await });
    }
    while stopping.join_next().await.is_some() {}
    inner.remotes.host_params.clear();
}

#[cfg(test)]
#[path = "remote_lifecycle_tests.rs"]
mod tests;
