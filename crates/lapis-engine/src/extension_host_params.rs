//! What the host tells an extension's long-lived process that is not part of any config
//! (`protocol/v1/lapis-extension-sidecar.md`, `hostParams`): memory only, never stored,
//! logged, announced or shown.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use lapis_extensions::{
    ExtensionError, HOST_PARAMS_CHANGED, RESERVED_PARAMS, host_params_changed_params,
};
use serde_json::{Map, Value};

use crate::remote_call::{Caller, configure_all};
use crate::remote_registry::key;
use crate::{EngineError, LapisEngine, Result};

/// The params of each extension, by its id in lower case. `Debug` shows only the ids.
#[derive(Default)]
pub(crate) struct HostParams(Mutex<HashMap<String, Map<String, Value>>>);

impl fmt::Debug for HostParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        f.debug_list().entries(held.keys()).finish()
    }
}

impl HostParams {
    /// What was last set for the extension; empty when nothing was.
    pub(crate) fn get(&self, extension_id: &str) -> Map<String, Value> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(&key(extension_id)).cloned().unwrap_or_default()
    }

    fn set(&self, extension_id: &str, params: Map<String, Value>) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.insert(key(extension_id), params);
    }

    pub(crate) fn clear(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

impl LapisEngine {
    /// Gives extension `extension_id` (any case) the host's own parameters, such as OAuth
    /// client ids, replacing whatever was set before. They are kept in memory only: never in
    /// records.db, a log, an event, an error or a DTO, and gone when the engine closes. Core
    /// never reads them.
    ///
    /// A process of the extension gets them in `initialize.hostParams` at every start. For a
    /// `Remote` they are also members of every `configure` and `authorize`. A call while the
    /// process runs sends the notification `hostParamsChanged` and, for a `Remote`, every
    /// instance's `configure` again; it never restarts the process. A `Service` gets
    /// `initialize.hostParams` and `hostParamsChanged`, and `extension_call` leaves its
    /// params alone. Errors:
    /// `extension.notFound`; `sync.invalidRemoteConfig` (`data.paths`, like `/remoteId`) for a
    /// member named `remoteId`, `config`, `secrets` or `protocolVersion`.
    pub async fn set_extension_host_params(
        &self,
        extension_id: &str,
        params: Map<String, Value>,
    ) -> Result<()> {
        let id = extension_id.to_owned();
        self.run(|inner| async move {
            let listed = {
                let manager = inner.manager.clone();
                crate::blocking_count::spawn(move || manager.list()).await??
            };
            let record = listed
                .into_iter()
                .find(|r| r.id.eq_ignore_ascii_case(&id))
                .ok_or(ExtensionError::NotFound(id))?;
            let reserved: Vec<String> = RESERVED_PARAMS
                .iter()
                .filter(|name| params.contains_key(**name))
                .map(|name| format!("/{name}"))
                .collect();
            if !reserved.is_empty() {
                let why = "those names are the host's own; host params may not use them";
                return Err(EngineError::invalid_remote_config(reserved, why));
            }
            inner.remotes.host_params.set(&record.id, params.clone());
            if let Some(daemon) = inner.remotes.daemon(&record.id)
                && daemon.notify(HOST_PARAMS_CHANGED, &host_params_changed_params(&params))
            {
                // An instance the sidecar refuses shows it in its status.
                let _ = configure_all(&inner, &record.id, Caller::Daemon(&daemon)).await;
            } else if let Some(daemon) = inner.services.daemon(&record.id) {
                // A `Service` has no instance to configure again.
                daemon.notify(HOST_PARAMS_CHANGED, &host_params_changed_params(&params));
            }
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
#[path = "extension_host_params_tests.rs"]
mod tests;
