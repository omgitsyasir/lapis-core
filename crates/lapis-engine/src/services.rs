//! The processes of `Service` extensions (`protocol/v1/lapis-sync.md` §7): one per enabled,
//! usable extension, started at open or at the first call, and stopped when it is disabled,
//! uninstalled, updated or the engine closes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use lapis_domain::{DiagnosticLevel, DiagnosticSource, ServiceStart};
use lapis_extensions::{DaemonInfo, DaemonKind, DaemonState, ExtensionError, SidecarDaemon};
use tokio::task::JoinSet;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::remote_registry::{key, locked};
use crate::service_feed::Subscription;
use crate::service_hooks::ServiceHooks;
use crate::sync_effects::blocking;
use crate::{EngineError, Result};

/// The processes of the `Service` extensions, and what is known of how they ended.
#[derive(Debug, Default)]
pub(crate) struct Services {
    daemons: Mutex<HashMap<String, Arc<SidecarDaemon>>>,
    /// Why a `Failed` process is, where that has a code of its own.
    failures: Mutex<HashMap<String, &'static str>>,
    /// The last reason of each process of either kind, for `extension_processes`.
    notes: Mutex<HashMap<String, Option<String>>>,
    /// Extensions whose unknown `service.events` were said, once each.
    warned: Mutex<HashSet<String>>,
    /// The texts being fetched from providers, for `getPresenceText` and `presence_text`.
    pub(crate) presence: crate::presence_text::Flights,
    /// How many requests each process has made this second.
    pub(crate) request_limits: crate::service_requests::RequestLimits,
    /// Who hears of the run events, and the runs there are.
    pub(crate) feed: crate::service_feed::ServiceFeed,
    /// Held while a process is made, so that two calls start one.
    pub(crate) start_gate: tokio::sync::Mutex<()>,
}

impl Services {
    pub(crate) fn daemon(&self, extension_id: &str) -> Option<Arc<SidecarDaemon>> {
        locked(&self.daemons).get(&key(extension_id)).cloned()
    }

    /// Every process, by its extension's id in lower case.
    pub(crate) fn snapshot(&self) -> Vec<(String, Arc<SidecarDaemon>)> {
        let held = locked(&self.daemons);
        held.iter()
            .map(|(k, d)| (k.clone(), Arc::clone(d)))
            .collect()
    }

    fn take_daemon(&self, extension_id: &str) -> Option<Arc<SidecarDaemon>> {
        locked(&self.daemons).remove(&key(extension_id))
    }

    fn take_daemons(&self) -> Vec<Arc<SidecarDaemon>> {
        locked(&self.daemons).drain().map(|(_, d)| d).collect()
    }

    pub(crate) fn set_failure(&self, extension_id: &str, code: Option<&'static str>) {
        let mut failures = locked(&self.failures);
        match code {
            Some(code) => failures.insert(key(extension_id), code),
            None => failures.remove(&key(extension_id)),
        };
    }

    /// The code a `Failed` process failed with, when it has one of its own.
    pub(crate) fn failed_code(&self, extension_id: &str) -> Option<&'static str> {
        let daemon = self.daemon(extension_id)?;
        if daemon.state() != DaemonState::Failed {
            return None;
        }
        locked(&self.failures).get(&key(extension_id)).copied()
    }

    /// What the last state change of a process of either kind said, if anything.
    pub(crate) fn note_state(&self, extension_id: &str, message: Option<String>) {
        locked(&self.notes).insert(key(extension_id), message);
    }

    pub(crate) fn message_of(&self, extension_id: &str) -> Option<String> {
        locked(&self.notes)
            .get(&key(extension_id))
            .cloned()
            .flatten()
    }

    fn forget(&self, extension_id: &str) {
        self.set_failure(extension_id, None);
        locked(&self.notes).remove(&key(extension_id));
    }
}

/// Starts the process of every enabled `Service` that starts at open and may run now. Nothing
/// here fails the open: a refusal is logged with the id.
pub(crate) async fn start_at_open(inner: &Arc<Inner>) {
    let all = blocking(inner, |inner| Ok(inner.manager.services())).await;
    for info in all.unwrap_or_default() {
        if info.enabled && info.service_start == Some(ServiceStart::Open) {
            let _gate = inner.services.start_gate.lock().await;
            if inner.services.daemon(&info.extension_id).is_some() {
                continue;
            }
            if let Err(error) = start(inner, &info.extension_id).await {
                let text = format!(
                    "service {} was not started: {}",
                    info.extension_id, error.message
                );
                let note = entry(
                    DiagnosticLevel::Warning,
                    DiagnosticSource::Extension,
                    error.code,
                    text,
                    None,
                );
                inner.log.record(vec![note]).await;
            }
        }
    }
}

/// The process of `Service` extension `id`, started when there is none. The refusals of
/// `daemon_target` pass through with their own codes.
pub(crate) async fn ensure_running(inner: &Arc<Inner>, id: &str) -> Result<Arc<SidecarDaemon>> {
    let _gate = inner.services.start_gate.lock().await;
    match inner.services.daemon(id) {
        Some(daemon) => Ok(daemon),
        None => start(inner, id).await,
    }
}

/// Makes the process. The caller holds `start_gate`.
async fn start(inner: &Arc<Inner>, id: &str) -> Result<Arc<SidecarDaemon>> {
    if inner.closing.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(EngineError::shutting_down());
    }
    let named = id.to_owned();
    let info = blocking(inner, move |inner| {
        let info = inner.manager.daemon_info(&named)?;
        if info.kind != DaemonKind::Service {
            return Err(ExtensionError::NotADaemon(info.extension_id).into());
        }
        let connectivity = inner.connectivity.borrow().clone();
        inner.manager.daemon_target(&named, &connectivity)?;
        Ok(info)
    })
    .await?;
    warn_unknown_events(inner, &info).await;
    let events = (info.service_events.iter())
        .filter(|name| lapis_domain::is_known_service_event(name))
        .cloned()
        .collect();
    let subscription = Subscription {
        events,
        library: info.library,
    };
    inner
        .services
        .feed
        .subscribe(&info.extension_id, subscription);
    let hooks = Arc::new(ServiceHooks::new(inner, &info.extension_id, info.friends));
    let host = Arc::clone(&inner.sidecars);
    let daemon = SidecarDaemon::start(host, &info.extension_id, DaemonKind::Service, hooks);
    let daemon = Arc::new(daemon);
    locked(&inner.services.daemons).insert(key(&info.extension_id), Arc::clone(&daemon));
    Ok(daemon)
}

/// Said once for each extension while the engine runs (one entry), when its process is first
/// started:
/// `service.events` names this engine does not send (they are ignored), and events listed by
/// a service that lacks the `library` permission (none is delivered).
async fn warn_unknown_events(inner: &Arc<Inner>, info: &DaemonInfo) {
    let extension = &info.extension_id;
    if info.service_events.is_empty() || !locked(&inner.services.warned).insert(key(extension)) {
        return;
    }
    let unknown: Vec<&str> = (info.service_events.iter())
        .map(String::as_str)
        .filter(|name| !lapis_domain::is_known_service_event(name))
        .collect();
    let mut texts = Vec::new();
    if !unknown.is_empty() {
        texts.push(format!(
            "service {extension} lists events this engine does not send: {}; they are ignored",
            unknown.join(", ")
        ));
    }
    if !info.library {
        texts.push(format!(
            "service {extension} lists events but does not hold the `library` permission; none is sent"
        ));
    }
    if texts.is_empty() {
        return;
    }
    let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Extension);
    let note = entry(
        level,
        source,
        "extension.serviceEventIgnored",
        texts.join("; "),
        None,
    );
    inner.log.record(vec![note]).await;
}

/// An extension was enabled: a process that failed is started again (its exits are
/// forgotten), and a `Service` that starts at open runs.
pub(crate) async fn enable(inner: &Arc<Inner>, id: &str) {
    if let Some(daemon) = inner.services.daemon(id) {
        if matches!(daemon.state(), DaemonState::Failed | DaemonState::Stopped) {
            daemon.restart();
        }
        return;
    }
    let named = id.to_owned();
    let info = blocking(inner, move |inner| Ok(inner.manager.daemon_info(&named)?)).await;
    if let Ok(info) = info
        && info.kind == DaemonKind::Service
        && info.service_start == Some(ServiceStart::Open)
    {
        let _ = ensure_running(inner, id).await;
    }
}

/// Ends the extension's process (`shutdown`, then a kill after 10 s); calls in flight fail.
pub(crate) async fn stop_extension(inner: &Arc<Inner>, id: &str) {
    // Taken under the gate, so a start under way has put its process in first.
    let taken = {
        let _gate = inner.services.start_gate.lock().await;
        inner.services.take_daemon(id)
    };
    inner.services.feed.unsubscribe(id);
    if let Some(daemon) = taken {
        daemon.stop().await;
        inner.services.forget(id);
    }
}

/// Starts the process over after a change of the extension's config or secrets, when one runs.
pub(crate) fn restart_if_running(inner: &Arc<Inner>, id: &str) {
    if let Some(daemon) = inner.services.daemon(id) {
        daemon.restart();
    }
}

/// Ends every process, in parallel, before the engine closes.
pub(crate) async fn stop_all(inner: &Arc<Inner>) {
    let mut stopping = JoinSet::new();
    // `closing` is set before this runs; a start that got past it puts its process in first.
    let taken = {
        let _gate = inner.services.start_gate.lock().await;
        inner.services.take_daemons()
    };
    inner.services.feed.close_all();
    for daemon in taken {
        stopping.spawn(async move { daemon.stop().await });
    }
    while stopping.join_next().await.is_some() {}
}

/// Brings the processes in line with what the extensions can do now, after a reload: those no
/// longer usable stop, those newly usable that start at open start.
pub(crate) async fn after_reload(inner: &Arc<Inner>) {
    let listed = blocking(inner, |inner| Ok(inner.manager.services()))
        .await
        .unwrap_or_default();
    let mut ids: Vec<String> = listed.iter().map(|i| i.extension_id.clone()).collect();
    for (name, _) in inner.services.snapshot() {
        if !ids.iter().any(|id| key(id) == name) {
            ids.push(name);
        }
    }
    for id in ids {
        let named = id.clone();
        let usable = blocking(inner, move |inner| {
            let connectivity = inner.connectivity.borrow().clone();
            Ok(inner.manager.daemon_target(&named, &connectivity).is_ok())
        })
        .await
        .unwrap_or(false);
        let running = inner.services.daemon(&id).is_some();
        let opens = listed.iter().any(|i| {
            key(&i.extension_id) == key(&id) && i.service_start == Some(ServiceStart::Open)
        });
        match (usable, running) {
            (false, true) => stop_extension(inner, &id).await,
            (true, false) if opens => {
                let _ = ensure_running(inner, &id).await;
            }
            _ => {}
        }
    }
}
