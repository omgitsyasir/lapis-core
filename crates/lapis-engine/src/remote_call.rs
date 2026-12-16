//! Calls to a sidecar that every part of the engine makes the same way: `configure` of an
//! instance and `status`, and what their answers do to the instance.

use std::sync::Arc;

use lapis_domain::{DiagnosticLevel, DiagnosticSource, RemoteStatus, with_defaults};
use lapis_extensions::{
    CallError, ConfigureParams, DaemonHandle, SidecarDaemon, remote_params, status_result,
};
use lapis_store::RemoteRow;
use serde_json::Value;
use std::collections::BTreeMap;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::remote_registry::RemoteInstance;
use crate::remote_scrub::Scrubber;
use crate::sync_effects::blocking;
use crate::{EngineError, EngineEvent};

/// The longest sidecar message kept in a status or an error.
pub(crate) const MESSAGE_CAP: usize = 1024;

/// Who makes a call: the handle given to `on_ready`, which works before the process is
/// `Running`, or the daemon itself, which waits for it.
pub(crate) enum Caller<'a> {
    Handle(&'a DaemonHandle),
    Daemon(&'a SidecarDaemon),
}

impl Caller<'_> {
    pub(crate) async fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
        match self {
            Self::Handle(handle) => handle.call(method, params).await,
            Self::Daemon(daemon) => daemon.call(method, params).await,
        }
    }
}

/// Why `configure` did not work out.
#[derive(Debug)]
pub(crate) enum ConfigureError {
    /// The sidecar refused the config; these are the JSON pointers it blamed.
    Invalid(Vec<String>),
    Call(CallError),
    Local(EngineError),
}

/// The stored secrets of an instance. A keychain that can't be read is `{}`, said once.
async fn secrets_of(
    inner: &Arc<Inner>,
    extension_id: &str,
    remote_id: &str,
    schema: &Value,
) -> BTreeMap<String, String> {
    let (id, remote, schema) = (
        extension_id.to_owned(),
        remote_id.to_owned(),
        schema.clone(),
    );
    let read = blocking(inner, move |inner| {
        Ok(inner.manager.instance_secrets(&id, &remote, &schema))
    })
    .await;
    match read {
        Ok(Ok(found)) => found,
        _ => {
            if inner.remotes.first_warning(extension_id) {
                let message = format!(
                    "{extension_id} starts without its secrets: the keychain can't be used"
                );
                let warning = entry(
                    DiagnosticLevel::Warning,
                    DiagnosticSource::Extension,
                    "extension.secretStoreUnavailable",
                    message,
                    None,
                );
                inner.log.record(vec![warning]).await;
            }
            BTreeMap::new()
        }
    }
}

/// Sends `configure` for the instance `row`: its config with the schema's defaults, its
/// secrets and the extension's host params.
pub(crate) async fn configure_instance(
    inner: &Arc<Inner>,
    extension_id: &str,
    row: &RemoteRow,
    caller: &Caller<'_>,
) -> Result<(), ConfigureError> {
    let id = extension_id.to_owned();
    let info = blocking(inner, move |inner| Ok(inner.manager.remote_info(&id)?))
        .await
        .map_err(ConfigureError::Local)?;
    let schema = info.manifest.instance_schema;
    let params = ConfigureParams {
        remote_id: row.remote_id.clone(),
        config: with_defaults(&schema, &row.config),
        secrets: secrets_of(inner, extension_id, &row.remote_id, &schema).await,
        host: inner.remotes.host_params.get(extension_id),
    };
    match caller.call("configure", params.to_value()).await {
        Ok(_) => Ok(()),
        Err(CallError::Failed(failure)) if failure.code == "remote.invalid-config" => {
            Err(ConfigureError::Invalid(failure.paths()))
        }
        Err(error) => Err(ConfigureError::Call(error)),
    }
}

/// What a failed call says of an instance: an error status with the sidecar's code, its
/// message scrubbed.
pub(crate) async fn failure_status(
    inner: &Arc<Inner>,
    extension_id: &str,
    remote_id: &str,
    error: &CallError,
) -> RemoteStatus {
    match error {
        CallError::Failed(failure) => {
            let scrubber = Scrubber::new(inner, extension_id, Some(remote_id)).await;
            RemoteStatus::error(&failure.code, &scrubber.text(&failure.message, MESSAGE_CAP))
        }
        CallError::NotRunning => RemoteStatus::error(
            crate::remote_codes::NOT_RUNNING,
            "the extension is not running",
        ),
        CallError::Timeout => {
            RemoteStatus::error("remote.failed", "the extension did not answer in time")
        }
        CallError::Unsupported => RemoteStatus::error(
            "remote.failed",
            "the extension does not implement the method",
        ),
    }
}

/// Sends `configure` for every instance of the extension and notes each outcome in the
/// instance's status. A process that does not answer at all ends it with its error; else the
/// instances that took their config are returned.
pub(crate) async fn configure_all(
    inner: &Arc<Inner>,
    extension_id: &str,
    caller: Caller<'_>,
) -> Result<Vec<Arc<RemoteInstance>>, CallError> {
    let mut configured = Vec::new();
    for instance in inner.remotes.instances_of(extension_id) {
        let row = instance.row();
        let outcome = configure_instance(inner, extension_id, &row, &caller).await;
        let status = match outcome {
            Ok(()) => {
                instance.set_invalid(None);
                configured.push(instance);
                continue;
            }
            Err(ConfigureError::Invalid(paths)) => {
                instance.set_invalid(Some(paths));
                RemoteStatus::error("remote.invalid-config", "the sidecar refused the config")
            }
            Err(ConfigureError::Call(error @ (CallError::NotRunning | CallError::Timeout))) => {
                return Err(error);
            }
            Err(ConfigureError::Call(error)) => {
                failure_status(inner, extension_id, &row.remote_id, &error).await
            }
            Err(ConfigureError::Local(error)) => RemoteStatus::error(error.code, &error.message),
        };
        instance.set_status(status);
        inner.publish(EngineEvent::RemotesChanged);
    }
    Ok(configured)
}

/// Asks the sidecar for the instance's `status` and keeps the answer; a failed call is an
/// error status. True when the status changed.
pub(crate) async fn refresh_status(
    inner: &Arc<Inner>,
    instance: &RemoteInstance,
    caller: Caller<'_>,
) -> bool {
    let (extension, remote_id) = (instance.extension(), instance.remote_id());
    let answer = caller.call("status", remote_params(&remote_id)).await;
    let status = match answer {
        Ok(value) => match status_result(&value) {
            Ok(status) => status,
            Err(why) => RemoteStatus::error("remote.failed", &why),
        },
        Err(error) => failure_status(inner, &extension, &remote_id, &error).await,
    };
    store_status(inner, instance, status).await
}

/// The longest status message that is kept.
const STATUS_MESSAGE: usize = 1024;

/// Keeps `status` (its message scrubbed); true when it differs from the last.
pub(crate) async fn store_status(
    inner: &Arc<Inner>,
    instance: &RemoteInstance,
    mut status: RemoteStatus,
) -> bool {
    if let Some(message) = status.message.take() {
        let scrubber =
            Scrubber::new(inner, &instance.extension(), Some(&instance.remote_id())).await;
        status.message = Some(scrubber.text(&message, STATUS_MESSAGE));
    }
    let changed = instance.status() != status;
    instance.set_status(status);
    changed
}
