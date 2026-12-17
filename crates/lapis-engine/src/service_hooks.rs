//! The engine's side of a `Service` extension's process (`protocol/v1/lapis-sync.md` §7):
//! what `initialize` carries, and what the process's life and voice become.

use std::sync::{Arc, Weak};

use lapis_extensions::{
    BoxFuture, CallError, DaemonHandle, DaemonHooks, DaemonReason, DaemonState, InitParams, Note,
    SidecarRequest, read_note,
};
use serde_json::Value;

use crate::daemon_notify::state_changed;
use crate::engine::Inner;
use crate::friends::{inbox, transport};
use crate::remote_events::{forward, log_line};

#[derive(Debug)]
pub(crate) struct ServiceHooks {
    inner: Weak<Inner>,
    /// The extension's id as recorded.
    extension: String,
    /// Whether it holds the `friends` permission.
    friends: bool,
}

impl ServiceHooks {
    pub(crate) fn new(inner: &Arc<Inner>, extension: &str, friends: bool) -> Self {
        Self {
            inner: Arc::downgrade(inner),
            extension: extension.to_owned(),
            friends,
        }
    }
}

impl DaemonHooks for ServiceHooks {
    fn init_params(&self) -> InitParams {
        let Some(inner) = self.inner.upgrade() else {
            return InitParams::default();
        };
        InitParams {
            device_id: inner.device_id.clone(),
            engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            remote_ids: None,
            host_params: inner.remotes.host_params.for_sidecar(&self.extension),
        }
    }

    /// A `Service` has nothing to set up. Its outbox opens here, with what it missed of the
    /// runs under way, so that it is the first thing the process hears after `initialize`.
    fn on_ready(&self, handle: DaemonHandle) -> BoxFuture<'_, Result<(), CallError>> {
        if let Some(inner) = self.inner.upgrade() {
            inner.services.feed.open(&self.extension, handle);
            if self.friends {
                transport::up(&inner, &self.extension);
            }
        }
        Box::pin(async { Ok(()) })
    }

    fn on_state(&self, state: DaemonState, restarts: u32, reason: Option<DaemonReason>) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        if !matches!(state, DaemonState::Starting | DaemonState::Running) {
            inner.services.feed.close(&self.extension);
            if self.friends {
                transport::down(&inner, &self.extension);
            }
        }
        let failed = state_changed(&inner, &self.extension, state, restarts, reason);
        inner.services.set_failure(&self.extension, failed);
    }

    fn on_notification(&self, method: String, params: Value) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        match method.as_str() {
            // Only the engine's log hears of it.
            "log" => {
                if let Ok(Note::Log { line }) = read_note(&method, &params) {
                    log_line(&inner, &self.extension, &line);
                }
            }
            // Core's alone: never a host event, never counted against the limit.
            name if name.starts_with("friend.") => {
                inbox::intercept(&inner, &self.extension, self.friends, name, params);
            }
            _ => forward(&inner, &self.extension, method, params),
        }
    }

    /// A request of the service: answered on its own task, so that this returns at once.
    fn on_request(&self, request: SidecarRequest) {
        match self.inner.upgrade() {
            Some(inner) => {
                let handled =
                    crate::service_requests::handle(inner, self.extension.clone(), request);
                tokio::spawn(handled);
            }
            None => request.not_found(),
        }
    }

    fn on_log(&self, line: String) {
        if let Some(inner) = self.inner.upgrade() {
            log_line(&inner, &self.extension, &line);
        }
    }
}
