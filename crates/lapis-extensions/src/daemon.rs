//! One long-lived sidecar per extension (`protocol/v1/lapis-sync.md` §6.2): started, kept
//! running, started again with backoff when it exits, and stopped. What it is for (the
//! engine's `configure` calls and the notifications it sends) is reached through
//! [`DaemonHooks`].

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout_at};

use crate::SidecarHost;
use crate::daemon_channel::{CallError, DaemonChannel, ProgressFn};
pub use crate::daemon_hooks::{
    BoxFuture, DaemonHandle, DaemonHooks, DaemonKind, DaemonReason, InitParams,
};
use crate::daemon_run::supervise;
use crate::daemon_state::DaemonState;
use crate::remote_wire::time_limit;

/// What the supervisor shows and its owner reads.
#[derive(Debug, Clone)]
pub(crate) struct Status {
    pub state: DaemonState,
    pub restarts: u32,
    /// Set while `Running`.
    pub channel: Option<DaemonChannel>,
}

pub(crate) enum Command {
    /// Stop and start again (a config change), or start again after `Failed`.
    Restart,
    Stop(oneshot::Sender<()>),
}

pub(crate) struct Shared {
    pub status: watch::Sender<Status>,
    pub hooks: Arc<dyn DaemonHooks>,
    data_dir: Mutex<Option<PathBuf>>,
}

impl Shared {
    pub fn set_data_dir(&self, dir: PathBuf) {
        *self.data_dir.lock().unwrap_or_else(PoisonError::into_inner) = Some(dir);
    }

    /// Publishes a state, then tells the hooks.
    pub fn publish(
        &self,
        state: DaemonState,
        restarts: u32,
        channel: Option<DaemonChannel>,
        reason: Option<DaemonReason>,
    ) {
        self.status.send_replace(Status {
            state,
            restarts,
            channel,
        });
        self.hooks.on_state(state, restarts, reason);
    }
}

/// The long-lived process of one extension.
pub struct SidecarDaemon {
    shared: Arc<Shared>,
    commands: mpsc::UnboundedSender<Command>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for SidecarDaemon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SidecarDaemon")
            .field("state", &self.state())
            .finish()
    }
}

impl SidecarDaemon {
    /// Starts supervising the program of the `Remote` or `Service` extension `id`. Inside a tokio runtime;
    /// returns at once (the state is `Starting`).
    pub fn start(
        host: Arc<SidecarHost>,
        id: &str,
        kind: DaemonKind,
        hooks: Arc<dyn DaemonHooks>,
    ) -> Self {
        let status = Status {
            state: DaemonState::Starting,
            restarts: 0,
            channel: None,
        };
        let shared = Arc::new(Shared {
            status: watch::Sender::new(status),
            hooks,
            data_dir: Mutex::default(),
        });
        let (commands, inbox) = mpsc::unbounded_channel();
        let task = tokio::spawn(supervise(
            Arc::clone(&shared),
            host,
            id.to_owned(),
            kind,
            inbox,
        ));
        Self {
            shared,
            commands,
            task: Mutex::new(Some(task)),
        }
    }

    pub fn state(&self) -> DaemonState {
        self.shared.status.borrow().state
    }

    /// How many times the process was started again.
    pub fn restarts(&self) -> u32 {
        self.shared.status.borrow().restarts
    }

    /// The extension's data folder, once a start has got as far as making it.
    pub fn data_dir(&self) -> Option<PathBuf> {
        self.shared
            .data_dir
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Calls `method` with its time limit. While the process starts or waits to be started
    /// again, the call waits (within its limit); with the daemon `Failed` or `Stopped` it
    /// fails at once with [`CallError::NotRunning`], as does a call in flight when the
    /// process ends.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
        self.call_with_progress(method, params, None).await
    }

    /// [`call`](Self::call) with an explicit time limit, which also covers the wait for a
    /// process that starts or is in backoff. At the limit the call fails with
    /// [`CallError::Timeout`] and `$/cancel` is sent for it.
    pub async fn call_with_limit(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, CallError> {
        self.call_limited(method, params, limit, None).await
    }

    /// [`call`](Self::call), telling `progress` of the call's `progress` notifications.
    pub async fn call_with_progress(
        &self,
        method: &str,
        params: Value,
        progress: Option<ProgressFn>,
    ) -> Result<Value, CallError> {
        self.call_limited(method, params, time_limit(method), progress)
            .await
    }

    async fn call_limited(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
        progress: Option<ProgressFn>,
    ) -> Result<Value, CallError> {
        let deadline = Instant::now() + limit;
        let mut status = self.shared.status.subscribe();
        loop {
            let (state, channel) = {
                let now = status.borrow_and_update();
                (now.state, now.channel.clone())
            };
            match (state, channel) {
                (DaemonState::Running, Some(channel)) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    return channel
                        .call_with_progress(method, params, left, progress)
                        .await;
                }
                (DaemonState::Failed | DaemonState::Stopped, _) => {
                    return Err(CallError::NotRunning);
                }
                _ => match timeout_at(deadline, status.changed()).await {
                    Err(_) => return Err(CallError::Timeout),
                    Ok(Err(_)) => return Err(CallError::NotRunning),
                    Ok(Ok(())) => {}
                },
            }
        }
    }

    /// Sends a notification when the process is running; whether it was sent.
    pub fn notify(&self, method: &str, params: &Value) -> bool {
        let channel = self.shared.status.borrow().channel.clone();
        channel
            .inspect(|channel| channel.notify(method, params))
            .is_some()
    }

    /// Stops the process (`shutdown`, then a kill after 10 s) and starts it again: `initialize`,
    /// then the hooks' `on_ready`. For a `Failed` daemon this is the way back (the policy is
    /// reset). Returns at once.
    pub fn restart(&self) {
        // A daemon that was stopped has no supervisor to hear it.
        let _ = self.commands.send(Command::Restart);
    }

    /// Stops the process for good: `shutdown`, up to 10 s for it to exit, then its tree is
    /// killed. Pending calls fail with [`CallError::NotRunning`].
    pub async fn stop(&self) {
        let (done, stopped) = oneshot::channel();
        if self.commands.send(Command::Stop(done)).is_ok() {
            // An error means the supervisor ended on its own.
            let _ = stopped.await;
        }
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            let _ = task.await;
        }
    }
}

impl Drop for SidecarDaemon {
    fn drop(&mut self) {
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            task.abort();
        }
    }
}

/// How long a process has to leave after `shutdown`.
pub(crate) const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

#[cfg(test)]
#[path = "daemon_life_tests.rs"]
mod life_tests;
#[cfg(test)]
#[path = "daemon_service_tests.rs"]
mod service_tests;
#[cfg(test)]
#[path = "daemon_support_tests.rs"]
mod support;
#[cfg(test)]
#[path = "daemon_tests.rs"]
mod tests;
