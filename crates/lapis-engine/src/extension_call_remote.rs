//! `extension_call` of a `Remote` extension: the instance it names, the host params of
//! `authorize`, and what an answer does to the instance.

use std::sync::Arc;
use std::time::Duration;

use lapis_extensions::{CallError, remote_params, status_result};
use serde_json::Value;
use tokio::time::timeout;

use crate::call_codes::call_error;
use crate::call_rules::CALL_TIME_LIMIT;
use crate::engine::Inner;
use crate::remote_call::store_status;
use crate::remote_events::{announce_status, usable, wake_if_newly_encrypted};
use crate::remote_open::ensure_running;
use crate::remote_registry::{RemoteInstance, key};
use crate::{EngineError, EngineEvent, Result};

/// How long the engine's own `status` after an `unlock`, `lock` or `test` may take.
const REFRESH_LIMIT: Duration = Duration::from_secs(30);

/// The instance `remote_id` when it is one of `extension`'s.
fn own(inner: &Inner, extension: &str, remote_id: &str) -> Result<Arc<RemoteInstance>> {
    let instance = inner
        .remotes
        .instance(remote_id)
        .filter(|i| key(&i.extension()) == key(extension))
        .ok_or_else(|| EngineError::remote_not_found(remote_id))?;
    Ok(instance)
}

pub(crate) async fn call_remote(
    inner: &Arc<Inner>,
    extension: &str,
    remote_id: Option<String>,
    method: &str,
    mut params: Value,
) -> Result<Value> {
    let instance = match &remote_id {
        Some(id) => Some(own(inner, extension, id)?),
        None => None,
    };
    let daemon = ensure_running(inner, extension).await?;
    if method == "authorize"
        && let Value::Object(members) = &mut params
    {
        // The host's own parameters win over what the call says.
        members.extend(inner.remotes.host_params.get(extension));
    }
    let answer = daemon
        .call_with_limit(method, params, CALL_TIME_LIMIT)
        .await;
    if let Some(instance) = &instance
        && matches!(answer, Ok(_) | Err(CallError::Failed(_)))
    {
        end_wait(inner, &instance.remote_id());
    }
    let value = match answer {
        Ok(value) => value,
        Err(error) => {
            let failed = inner.remotes.failed_code(extension);
            let rid = remote_id.as_deref();
            return Err(call_error(inner, extension, rid, method, failed, error).await);
        }
    };
    if let Some(instance) = instance {
        match method {
            "status" => {
                if let Ok(status) = status_result(&value) {
                    keep_status(inner, &instance, status).await;
                }
            }
            "unlock" | "lock" | "test" => {
                // Best effort: the call itself has succeeded.
                let refresh = refresh_status(inner, &instance, extension);
                let _ = timeout(REFRESH_LIMIT, refresh).await;
            }
            _ => {}
        }
    }
    Ok(value)
}

/// What the instance was waiting for may have happened: its wait ends and a pass is asked for.
fn end_wait(inner: &Inner, remote_id: &str) {
    let waiting = inner.sync.backoff.wait_of(remote_id) != crate::sync_backoff::Wait::None;
    inner.sync.backoff.clear(remote_id);
    if waiting {
        inner.sync.schedule.request(remote_id);
    }
}

/// Asks the process for the instance's `status` and keeps a good answer.
async fn refresh_status(inner: &Arc<Inner>, instance: &RemoteInstance, extension: &str) {
    let Some(daemon) = inner.remotes.daemon(extension) else {
        return;
    };
    let params = remote_params(&instance.remote_id());
    let answer = daemon
        .call_with_limit("status", params, REFRESH_LIMIT)
        .await;
    if let Ok(value) = answer
        && let Ok(status) = status_result(&value)
    {
        keep_status(inner, instance, status).await;
    }
}

/// Stores `status` on the instance like one the process reported; announces a change.
async fn keep_status(
    inner: &Arc<Inner>,
    instance: &RemoteInstance,
    status: lapis_domain::RemoteStatus,
) {
    let encrypted = instance.encrypted();
    if store_status(inner, instance, status).await {
        let current = instance.status();
        inner
            .sync
            .status_changed(&instance.remote_id(), usable(&current));
        wake_if_newly_encrypted(inner, instance, encrypted);
        announce_status(inner, &instance.remote_id(), &current);
        inner.publish(EngineEvent::RemotesChanged);
    }
}
