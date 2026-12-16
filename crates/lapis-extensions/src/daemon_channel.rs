//! The pipes of one long-lived sidecar process (`protocol/v1/lapis-sync.md` §6.3): requests
//! with increasing ids, up to 8 in flight, answered in any order; notifications at any time.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::task::AbortHandle;
use tokio::time::timeout;

pub use crate::daemon_error::{CallError, ChannelEnd};
use crate::daemon_io::{log_loop, read_loop, write_loop};
use crate::daemon_request::{REQUESTS_QUEUE, SidecarRequest, offer};
use crate::daemon_wire::{
    CallFailure, DaemonIncoming, METHOD_NOT_FOUND, SHUTDOWN_LINE, cancel_line, notification_line,
    request_line,
};
use crate::process::SidecarPipes;
use crate::remote_notes::{Note, Progress, read_note};

/// How many requests may be in flight.
pub(crate) const MAX_IN_FLIGHT: usize = 8;
/// How many notifications wait for the owner before the rest are dropped.
const NOTES_QUEUE: usize = 1024;
const WRITE_QUEUE: usize = 256;

/// Told about a `putBlob`/`getBlob` while it runs.
pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;
/// Where a sidecar's stderr lines go.
pub type LogFn = Arc<dyn Fn(String) + Send + Sync>;
/// A notification of the sidecar, in the order it came: method and params.
pub type Notification = (String, Value);

struct Slot {
    reply: oneshot::Sender<Result<Value, CallFailure>>,
    progress: Option<ProgressFn>,
}

pub(crate) struct Shared {
    writer: mpsc::Sender<Vec<u8>>,
    pending: Mutex<HashMap<u64, Slot>>,
    permits: Semaphore,
    next_id: AtomicU64,
    end: watch::Sender<Option<ChannelEnd>>,
    notes: mpsc::Sender<Notification>,
    requests: mpsc::Sender<SidecarRequest>,
    dropped: AtomicU64,
    tasks: Mutex<Vec<AbortHandle>>,
}

impl Shared {
    fn pending(&self) -> MutexGuard<'_, HashMap<u64, Slot>> {
        // Every change is one insert or remove, so a panic leaves the map usable.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the channel (the first reason stays), fails every call and stops the writer.
    pub(crate) fn close(&self, end: ChannelEnd) {
        self.end.send_if_modified(|current| {
            if current.is_some() {
                return false;
            }
            *current = Some(end);
            true
        });
        self.pending().clear();
        self.permits.close();
        let tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(writer) = tasks.first() {
            writer.abort();
        }
    }

    fn send(&self, line: Vec<u8>) {
        // A full queue means the sidecar is not reading; what is lost is advice or an answer
        // to a request that has no use.
        let _ = self.writer.try_send(line);
    }

    fn note(&self, method: String, params: Value) {
        if self.notes.try_send((method, params)).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn incoming(&self, incoming: DaemonIncoming) -> Result<(), String> {
        match incoming {
            DaemonIncoming::Response { id, outcome } => {
                let slot = self.pending().remove(&id);
                match slot {
                    Some(slot) => {
                        // The caller may have gone away at the same moment.
                        let _ = slot.reply.send(outcome);
                    }
                    // An answer to a cancelled (or answered) request is of no use.
                    None if id != 0 && id < self.next_id.load(Ordering::SeqCst) => {}
                    None => return Err("a response has an id that was never issued".into()),
                }
            }
            DaemonIncoming::Request { id, method, params } => {
                let request = SidecarRequest::new(id, method, params, self.writer.clone());
                offer(&self.requests, request);
            }
            DaemonIncoming::Notification { method, params } => self.notification(method, params),
        }
        Ok(())
    }

    fn notification(&self, method: String, params: Value) {
        if method == "progress"
            && let Ok(Note::Progress(progress)) = read_note(&method, &params)
        {
            let callback = self
                .pending()
                .get(&progress.request_id)
                .and_then(|s| s.progress.clone());
            if let Some(callback) = callback {
                callback(progress);
                return;
            }
        }
        self.note(method, params);
    }
}

/// The two ends of a running sidecar: calls out, notifications in. Cheap to clone.
#[derive(Clone)]
pub struct DaemonChannel {
    shared: Arc<Shared>,
}

impl fmt::Debug for DaemonChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DaemonChannel")
            .field("end", &*self.shared.end.borrow())
            .finish()
    }
}

impl DaemonChannel {
    /// Starts reading and writing `pipes`. stderr lines (cut to 8 KiB) go to `log`. Returns
    /// the notifications and the requests of the sidecar. Inside a tokio runtime.
    pub fn start(
        pipes: SidecarPipes,
        log: LogFn,
    ) -> (
        Self,
        mpsc::Receiver<Notification>,
        mpsc::Receiver<SidecarRequest>,
    ) {
        let (writer, queue) = mpsc::channel(WRITE_QUEUE);
        let (notes, inbox) = mpsc::channel(NOTES_QUEUE);
        let (requests, asked) = mpsc::channel(REQUESTS_QUEUE);
        let shared = Arc::new(Shared {
            writer,
            pending: Mutex::default(),
            permits: Semaphore::new(MAX_IN_FLIGHT),
            next_id: AtomicU64::new(1),
            end: watch::Sender::new(None),
            notes,
            requests,
            dropped: AtomicU64::new(0),
            tasks: Mutex::default(),
        });
        let handles = vec![
            tokio::spawn(write_loop(Arc::clone(&shared), pipes.stdin, queue)).abort_handle(),
            tokio::spawn(read_loop(Arc::clone(&shared), pipes.stdout)).abort_handle(),
            tokio::spawn(log_loop(pipes.stderr, log)).abort_handle(),
        ];
        *shared.tasks.lock().unwrap_or_else(PoisonError::into_inner) = handles;
        (Self { shared }, inbox, asked)
    }

    /// Calls `method`; gives up after `limit` (counted once it is in flight, not while it
    /// waits for one of the 8 places).
    pub async fn call(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, CallError> {
        self.call_with_progress(method, params, limit, None).await
    }

    /// [`call`](Self::call), telling `progress` of the `progress` notifications of the call.
    pub async fn call_with_progress(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
        progress: Option<ProgressFn>,
    ) -> Result<Value, CallError> {
        let shared = &*self.shared;
        let _place = shared
            .permits
            .acquire()
            .await
            .map_err(|_| CallError::NotRunning)?;
        let id = shared.next_id.fetch_add(1, Ordering::SeqCst);
        let (reply, answer) = oneshot::channel();
        {
            let mut pending = shared.pending();
            if shared.end.borrow().is_some() {
                return Err(CallError::NotRunning);
            }
            pending.insert(id, Slot { reply, progress });
        }
        // Until it is answered, giving up (a timeout, a dropped future) cancels the request.
        let mut guard = Cancel {
            shared,
            id,
            armed: true,
        };
        if shared
            .writer
            .send(request_line(id, method, &params))
            .await
            .is_err()
        {
            return Err(CallError::NotRunning);
        }
        let answered = timeout(limit, answer).await;
        guard.armed = answered.is_err();
        match answered {
            Err(_) => Err(CallError::Timeout),
            Ok(Err(_)) => Err(CallError::NotRunning),
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(failure))) if failure.rpc_code == METHOD_NOT_FOUND => {
                Err(CallError::Unsupported)
            }
            Ok(Ok(Err(failure))) => Err(CallError::Failed(failure)),
        }
    }

    /// Sends a notification (no answer, no id).
    pub fn notify(&self, method: &str, params: &Value) {
        self.shared.send(notification_line(method, params));
    }

    /// Asks the sidecar to exit (`shutdown`).
    pub fn send_shutdown(&self) {
        self.shared.send(SHUTDOWN_LINE.to_vec());
    }

    /// Resolves once the channel has ended, with how.
    pub async fn ended(&self) -> ChannelEnd {
        let mut end = self.shared.end.subscribe();
        match end.wait_for(Option::is_some).await {
            Ok(end) => end.clone().unwrap_or(ChannelEnd::Closed),
            Err(_) => ChannelEnd::Closed,
        }
    }

    /// Ends the channel from the outside, such as when the process is killed: every pending
    /// call fails with [`CallError::NotRunning`].
    pub fn close(&self) {
        self.shared.close(ChannelEnd::Closed);
    }

    /// How many notifications were dropped because the owner did not keep up.
    pub fn dropped_notifications(&self) -> u64 {
        self.shared.dropped.load(Ordering::Relaxed)
    }
}

/// Cancels a request that was not answered when it goes out of scope armed.
struct Cancel<'a> {
    shared: &'a Shared,
    id: u64,
    armed: bool,
}

impl Drop for Cancel<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.shared.pending().remove(&self.id);
            self.shared.send(cancel_line(self.id));
        }
    }
}

#[cfg(test)]
#[path = "daemon_channel_tests.rs"]
mod tests;
