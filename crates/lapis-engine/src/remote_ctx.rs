//! What one call of a sync instance to its sidecar works on, and how a failure of the sidecar
//! becomes a transport error.

use std::sync::Arc;

use lapis_extensions::CallError;
use serde_json::Value;

use crate::engine::Inner;
use crate::remote_call::{Caller, ConfigureError, MESSAGE_CAP, configure_instance};
use crate::remote_codes::NOT_RUNNING;
use crate::remote_registry::RemoteInstance;
use crate::remote_scrub::Scrubber;
use crate::remote_transport::{FAILED, bad};
use crate::sync_transport::TransportError;

/// What one call works on.
pub(crate) struct Ctx {
    pub inner: Arc<Inner>,
    pub instance: Arc<RemoteInstance>,
    pub extension: String,
}

impl Ctx {
    pub(crate) fn not_running(&self) -> TransportError {
        let code = self.inner.remotes.failed_code(&self.extension);
        TransportError {
            code: code.unwrap_or(NOT_RUNNING).to_owned(),
            message: format!("extension {} is not running", self.extension),
            retryable: code.is_none(),
        }
    }

    /// The sidecar's failure as a transport error: its code unchanged, its message scrubbed
    /// and cut to 1 KiB.
    pub(crate) async fn map(&self, error: CallError) -> TransportError {
        match error {
            CallError::Failed(failure) => {
                let id = self.instance.remote_id();
                let scrubber = Scrubber::new(&self.inner, &self.extension, Some(&id)).await;
                TransportError {
                    retryable: failure.retryable || failure.code == "remote.offline",
                    message: scrubber.text(&failure.message, MESSAGE_CAP),
                    code: failure.code,
                }
            }
            CallError::NotRunning => self.not_running(),
            CallError::Timeout => TransportError {
                code: FAILED.to_owned(),
                message: "timed out".to_owned(),
                retryable: true,
            },
            CallError::Unsupported => bad("the extension does not implement the method"),
        }
    }

    /// One call. An answer of `remote.unknown-instance` sends the instance's `configure`
    /// again and retries once.
    pub(crate) async fn call(
        &self,
        method: &str,
        params: Value,
        progress: Option<lapis_extensions::ProgressFn>,
    ) -> Result<Value, TransportError> {
        let Some(daemon) = self.inner.remotes.daemon(&self.extension) else {
            return Err(self.not_running());
        };
        let mut retry = true;
        loop {
            let answer = daemon
                .call_with_progress(method, params.clone(), progress.clone())
                .await;
            match answer {
                Ok(value) => return Ok(value),
                Err(CallError::Failed(failure))
                    if retry && failure.code == "remote.unknown-instance" =>
                {
                    retry = false;
                    let row = self.instance.row();
                    let caller = Caller::Daemon(&daemon);
                    match configure_instance(&self.inner, &self.extension, &row, &caller).await {
                        Ok(()) => {}
                        Err(ConfigureError::Call(error)) => return Err(self.map(error).await),
                        Err(ConfigureError::Invalid(_)) => {
                            return Err(bad("the sidecar refused the instance's config"));
                        }
                        Err(ConfigureError::Local(error)) => return Err(bad(error.message)),
                    }
                }
                Err(error) => return Err(self.map(error).await),
            }
        }
    }

    pub(crate) fn remote_id(&self) -> String {
        self.instance.remote_id()
    }
}
