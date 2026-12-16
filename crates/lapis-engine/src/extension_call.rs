//! Calling a method of an extension's process (`protocol/v1/lapis-sync.md` §5.2, §7, §8).
//!
//! What a host sends and what the process answers is never logged, stored, announced or put
//! in an error message; only the extension's id and the method's name may be named.

use std::sync::Arc;

use lapis_extensions::{DaemonKind, ExtensionError};
use serde_json::{Value, json};

use crate::call_codes::call_error;
use crate::call_rules::{CALL_TIME_LIMIT, CallTarget, check_call};
use crate::engine::Inner;
use crate::extension_call_remote::call_remote;
use crate::services::ensure_running;
use crate::sync_effects::blocking;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// Calls `method` of the process of extension `id` (any case) with `params` and returns
    /// the answer unchanged, within 60 s. `params` is an object (`null` is read as `{}`).
    ///
    /// A `Service` takes any method but `initialize`, `shutdown` and names starting `$/`;
    /// its process starts for the call when it is not running. A `Remote` takes `authorize`,
    /// `test`, `unlock`, `lock` and `status` with the `remoteId` of one of its instances, and
    /// methods named `x.*` with an optional one; `authorize` also carries the members set by
    /// `set_extension_host_params`. After a successful `unlock`, `lock` or `test` the engine
    /// asks the process for the instance's `status`, and a status it learns this way is kept
    /// like one the process reported itself. An answer to a call naming an instance ends that
    /// instance's wait for the user.
    ///
    /// Params, results and the data of an error are never logged or stored. Errors:
    /// `extension.notFound`, `extension.disabled`, `extension.notUsable`,
    /// `extension.callNotAllowed` (a method or params the engine does not pass on, a missing
    /// `remoteId`, or an extension that is neither `Remote` nor `Service`),
    /// `sync.remoteNotFound`, `extension.callFailed` (`data`: `{code, message, data}` as the
    /// process answered), `extension.callTimeout`, `extension.notRunning`,
    /// `extension.protocolMismatch`.
    pub async fn extension_call(&self, id: &str, method: &str, params: Value) -> Result<Value> {
        let (id, method) = (id.to_owned(), method.to_owned());
        self.run(|inner| async move { call(&inner, &id, &method, params).await })
            .await
    }
}

async fn call(inner: &Arc<Inner>, id: &str, method: &str, params: Value) -> Result<Value> {
    let named = id.to_owned();
    let info = blocking(inner, move |inner| Ok(inner.manager.daemon_info(&named)?)).await?;
    if !info.enabled {
        return Err(ExtensionError::Disabled(info.extension_id).into());
    }
    let target = check_call(info.kind, method, &params)?;
    let params = match params {
        Value::Null => json!({}),
        other => other,
    };
    match (info.kind, target) {
        (DaemonKind::Service, _) => {
            let daemon = ensure_running(inner, &info.extension_id).await?;
            let answer = daemon
                .call_with_limit(method, params, CALL_TIME_LIMIT)
                .await;
            match answer {
                Ok(value) => Ok(value),
                Err(error) => {
                    let failed = inner.services.failed_code(&info.extension_id);
                    let extension = &info.extension_id;
                    Err(call_error(inner, extension, None, method, failed, error).await)
                }
            }
        }
        (DaemonKind::Remote, CallTarget::Remote { remote_id }) => {
            call_remote(inner, &info.extension_id, remote_id, method, params).await
        }
        (DaemonKind::Remote, CallTarget::Service) => {
            Err(ExtensionError::NotADaemon(info.extension_id).into())
        }
    }
}
