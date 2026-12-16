//! The engine's side of a `Remote` extension's process (`protocol/v1/lapis-sync.md` §6.2):
//! what `initialize` carries, the `configure` of every instance, and what the process's
//! life and voice become.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_extensions::{
    BoxFuture, CallError, DaemonHandle, DaemonHooks, DaemonReason, DaemonState, InitParams,
};
use serde_json::Value;

use crate::EngineEvent;
use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::remote_call::{Caller, configure_all, refresh_status};
use crate::remote_codes::{CRASH_LOOP, reason_code};
use crate::remote_events::{log_line, on_notification};
use crate::remote_staging as staging;

#[derive(Debug)]
pub(crate) struct RemoteHooks {
    inner: Weak<Inner>,
    /// The extension's id as recorded.
    extension: String,
}

impl RemoteHooks {
    pub(crate) fn new(inner: &Arc<Inner>, extension: &str) -> Self {
        Self {
            inner: Arc::downgrade(inner),
            extension: extension.to_owned(),
        }
    }

    async fn ready(&self, handle: DaemonHandle) -> Result<(), CallError> {
        let inner = self.inner.upgrade().ok_or(CallError::NotRunning)?;
        let roots: Vec<PathBuf> = inner
            .remotes
            .instances_of(&self.extension)
            .iter()
            .map(|i| staging::root(&inner, &self.extension, &i.remote_id()))
            .collect();
        // Whatever a process before this one left half done.
        let cleared = crate::blocking_count::spawn(move || {
            roots.iter().for_each(|root| {
                let _ = staging::clear(root);
            });
        });
        let _ = cleared.await;
        let caller = Caller::Handle(&handle);
        let configured = configure_all(&inner, &self.extension, caller).await?;
        for instance in configured {
            // A restart is a reason to try again what was waiting for the process.
            let id = instance.remote_id();
            if inner.sync.backoff.wait_of(&id) != crate::sync_backoff::Wait::None {
                inner.sync.wake(&id);
            }
            if refresh_status(&inner, &instance, Caller::Handle(&handle)).await {
                inner.publish(EngineEvent::RemotesChanged);
            }
        }
        Ok(())
    }
}

impl DaemonHooks for RemoteHooks {
    fn init_params(&self) -> InitParams {
        let Some(inner) = self.inner.upgrade() else {
            return InitParams::default();
        };
        let instances = inner.remotes.instances_of(&self.extension);
        InitParams {
            device_id: inner.device_id.clone(),
            engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            remote_ids: instances.iter().map(|i| i.remote_id()).collect(),
            host_params: inner.remotes.host_params.get(&self.extension),
        }
    }

    fn on_ready(&self, handle: DaemonHandle) -> BoxFuture<'_, Result<(), CallError>> {
        Box::pin(self.ready(handle))
    }

    fn on_state(&self, state: DaemonState, restarts: u32, reason: Option<DaemonReason>) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let code = reason.as_ref().and_then(reason_code);
        let failed = (state == DaemonState::Failed).then_some(code).flatten();
        inner.remotes.set_failure(&self.extension, failed);
        let message = reason.as_ref().map(|reason| match code {
            Some(code) => format!("{code}: {reason}"),
            None => reason.to_string(),
        });
        if code == Some(CRASH_LOOP) && state == DaemonState::Failed {
            let text = format!(
                "extension {} exited too often and is not started again until it is enabled again",
                self.extension
            );
            let note = entry(
                DiagnosticLevel::Warning,
                DiagnosticSource::Extension,
                CRASH_LOOP,
                text,
                None,
            );
            let log = Arc::clone(&inner.log);
            tokio::spawn(async move { log.record(vec![note]).await });
        }
        inner.publish(EngineEvent::ExtensionProcessChanged {
            id: self.extension.clone(),
            state,
            restarts,
            message,
        });
        // What an instance's status shows depends on the process.
        inner.publish(EngineEvent::RemotesChanged);
    }

    fn on_notification(&self, method: String, params: Value) {
        if let Some(inner) = self.inner.upgrade() {
            on_notification(&inner, &self.extension, method, params);
        }
    }

    fn on_log(&self, line: String) {
        if let Some(inner) = self.inner.upgrade() {
            log_line(&inner, &self.extension, &line);
        }
    }
}
