//! What a `Remote` sidecar says without being asked (`protocol/v1/lapis-sync.md` §6.5).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::{DiagnosticLevel, DiagnosticSource, RemoteState, RemoteStatus};
use lapis_extensions::{Authorized, Note, read_note};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::EngineEvent;
use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::remote_call::{Caller, refresh_status, store_status};
use crate::remote_codes::NOTIFICATION_DROPPED;
use crate::remote_registry::{RemoteInstance, key, locked};
use crate::remote_scrub::Scrubber;
use crate::sync_dto::{SyncEventError, SyncEventState};

/// The most notifications a second, for each extension.
const MAX_PER_SECOND: u32 = 20;
/// The most bytes of params a second, for each extension.
const MAX_BYTES_PER_SECOND: usize = 64 * 1024;
const WINDOW: Duration = Duration::from_secs(1);
/// The longest line of a sidecar's stderr that is kept.
const LOG_LINE: usize = 8 * 1024;

/// One step of what a sidecar said, run in order.
pub(crate) type Job = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

#[derive(Debug)]
struct Window {
    start: Instant,
    count: u32,
    bytes: usize,
    reported: Option<Instant>,
}

/// How many notifications of each extension get through.
#[derive(Debug, Default)]
pub(crate) struct NoteLimits(Mutex<HashMap<String, Window>>);

/// What the limit makes of a notification.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Admit {
    Yes,
    /// Dropped; `report` is true for the first drop in a second.
    No {
        report: bool,
    },
}

impl NoteLimits {
    pub(crate) fn admit(&self, name: &str, bytes: usize, now: Instant) -> Admit {
        let mut windows = locked(&self.0);
        let window = windows.entry(key(name)).or_insert(Window {
            start: now,
            count: 0,
            bytes: 0,
            reported: None,
        });
        if now.duration_since(window.start) >= WINDOW {
            window.start = now;
            window.count = 0;
            window.bytes = 0;
        }
        if window.count < MAX_PER_SECOND && window.bytes + bytes <= MAX_BYTES_PER_SECOND {
            window.count += 1;
            window.bytes += bytes;
            return Admit::Yes;
        }
        let report = window
            .reported
            .is_none_or(|last| now.duration_since(last) >= WINDOW);
        if report {
            window.reported = Some(now);
        }
        Admit::No { report }
    }
}

/// The instance `remote_id` when it belongs to the extension.
fn own(inner: &Inner, extension_id: &str, remote_id: &str) -> Option<Arc<RemoteInstance>> {
    let instance = inner.remotes.instance(remote_id)?;
    (key(&instance.extension()) == key(extension_id)).then_some(instance)
}

/// A notification of the sidecar of extension `extension_id`, in the order it came.
pub(crate) fn on_notification(
    inner: &Arc<Inner>,
    extension_id: &str,
    method: String,
    params: Value,
) {
    let ext = extension_id.to_owned();
    let inner = Arc::clone(inner);
    match read_note(&method, &params) {
        Ok(Note::Other { method, params }) => forward(&inner, &ext, method, params),
        Ok(Note::Log { line }) => log_line(&inner, &ext, &line),
        // A `progress` that no call was waiting for.
        Ok(Note::Progress(_)) | Err(_) => {}
        Ok(note) => {
            let job = Box::pin(handle(Arc::clone(&inner), ext.clone(), note, params));
            enqueue(&inner, &ext, job);
        }
    }
}

async fn handle(inner: Arc<Inner>, ext: String, note: Note, params: Value) {
    match note {
        Note::Authorized(Authorized { remote_id, .. }) => {
            let Some(instance) = own(&inner, &ext, &remote_id) else {
                return;
            };
            if let Some(daemon) = inner.remotes.daemon(&ext) {
                refresh_status(&inner, &instance, Caller::Daemon(&daemon)).await;
            }
            inner
                .sync
                .status_changed(&remote_id, usable(&instance.status()));
            inner.publish(EngineEvent::RemotesChanged);
            let method = "authorized".to_owned();
            publish_scrubbed(&inner, ext, method, params).await;
        }
        Note::RemoteChanged { remote_id } => {
            if own(&inner, &ext, &remote_id).is_some() {
                remote_changed(&inner, &remote_id);
            }
        }
        Note::StatusChanged { remote_id, status } => {
            let Some(instance) = own(&inner, &ext, &remote_id) else {
                return;
            };
            let encrypted = instance.encrypted();
            store_status(&inner, &instance, status).await;
            inner
                .sync
                .status_changed(&remote_id, usable(&instance.status()));
            wake_if_newly_encrypted(&inner, &instance, encrypted);
            announce_status(&inner, &remote_id, &instance.status());
            inner.publish(EngineEvent::RemotesChanged);
        }
        Note::Progress(_) | Note::Log { .. } | Note::Other { .. } => {}
    }
}

/// A pass is due at once when a status is the first to say the instance encrypts
/// (`protocol/v1/lapis-sync.md` §6.8). `before` is what it was.
pub(crate) fn wake_if_newly_encrypted(inner: &Inner, instance: &RemoteInstance, before: bool) {
    if !before && instance.encrypted() {
        inner.sync.wake(&instance.remote_id());
    }
}

/// A pull is worth running for the instance: the scheduler takes it from here.
pub(crate) fn remote_changed(inner: &Arc<Inner>, remote_id: &str) {
    inner.sync.schedule.request(remote_id);
}

pub(crate) fn usable(status: &RemoteStatus) -> bool {
    matches!(status.state, RemoteState::Ok | RemoteState::Degraded)
}

pub(crate) fn announce_status(inner: &Inner, remote_id: &str, status: &RemoteStatus) {
    let state = match status.state {
        RemoteState::Ok => SyncEventState::Idle,
        RemoteState::Degraded => SyncEventState::Degraded,
        RemoteState::Offline => SyncEventState::Offline,
        RemoteState::AuthRequired => SyncEventState::AuthRequired,
        RemoteState::Locked => SyncEventState::Locked,
        RemoteState::Error => SyncEventState::Error,
    };
    let error = status.code.as_ref().map(|code| SyncEventError {
        code: code.clone(),
        message: status.message.clone().unwrap_or_default(),
    });
    inner.publish(EngineEvent::SyncStateChanged {
        state,
        remote_id: Some(remote_id.to_owned()),
        game_ids: None,
        datasets: None,
        error,
    });
}

/// Publishes a notification with every string of its params hidden when it holds a secret
/// or a host param of the extension.
async fn publish_scrubbed(inner: &Arc<Inner>, ext: String, method: String, params: Value) {
    let scrubber = Scrubber::for_extension(inner, &ext).await;
    let params = scrubber.value(params, usize::MAX);
    inner.publish(EngineEvent::ExtensionNotification {
        id: ext,
        method,
        params,
    });
}

pub(crate) fn forward(inner: &Arc<Inner>, ext: &str, method: String, params: Value) {
    let size = params.to_string().len();
    match inner.remotes.limits.admit(ext, size, Instant::now()) {
        Admit::Yes => {
            let (shared, name) = (Arc::clone(inner), ext.to_owned());
            let job =
                Box::pin(async move { publish_scrubbed(&shared, name, method, params).await });
            enqueue(inner, ext, job);
        }
        Admit::No { report: true } => {
            let message =
                format!("notifications of {ext} are dropped: at most 20 a second and 64 KiB");
            let note = entry(
                DiagnosticLevel::Warning,
                DiagnosticSource::Extension,
                NOTIFICATION_DROPPED,
                message,
                None,
            );
            let log = Arc::clone(&inner.log);
            tokio::spawn(async move { log.record(vec![note]).await });
        }
        Admit::No { report: false } => {}
    }
}

/// A line of the sidecar's stderr goes to the engine log, prefixed with the extension's id.
pub(crate) fn log_line(inner: &Arc<Inner>, ext: &str, line: &str) {
    // A chatty sidecar must not flood the log; the same limit as notifications, apart.
    let name = format!("log:{ext}");
    if inner
        .remotes
        .limits
        .admit(&name, line.len(), Instant::now())
        != Admit::Yes
    {
        return;
    }
    let (shared, name, line) = (Arc::clone(inner), ext.to_owned(), line.to_owned());
    let job = Box::pin(async move {
        let text = Scrubber::for_extension(&shared, &name)
            .await
            .text(&line, LOG_LINE);
        let note = entry(
            DiagnosticLevel::Info,
            DiagnosticSource::Extension,
            "extension.log",
            format!("{name}: {text}"),
            None,
        );
        shared.log.record(vec![note]).await;
    });
    enqueue(inner, ext, job);
}

/// Runs `job` after every job queued before it for the extension: one task per extension
/// drains its queue, so what a sidecar says is handled and published in the order it came.
pub(crate) fn enqueue(inner: &Inner, ext: &str, job: Job) {
    let mut queues = locked(&inner.remotes.ordered);
    let name = key(ext);
    let job = match queues.get(&name) {
        Some(queue) => match queue.send(job) {
            Ok(()) => return,
            Err(back) => back.0,
        },
        None => job,
    };
    let (queue, mut jobs) = mpsc::unbounded_channel::<Job>();
    let _ = queue.send(job);
    queues.insert(name, queue);
    tokio::spawn(async move {
        while let Some(job) = jobs.recv().await {
            job.await;
        }
    });
}

#[cfg(test)]
#[path = "remote_events_tests.rs"]
mod tests;
