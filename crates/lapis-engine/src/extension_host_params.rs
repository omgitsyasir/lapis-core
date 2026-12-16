//! What the host tells an extension's long-lived process that is not part of any config
//! (`protocol/v1/lapis-extension-sidecar.md`, `hostParams`): memory only, never stored,
//! logged, announced or shown.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lapis_domain::is_valid_extension_id;
use lapis_extensions::{
    ExtensionError, HOST_PARAMS_CHANGED, RESERVED_PARAMS, SidecarDaemon, host_params_changed_params,
};
use serde_json::{Map, Value};

use crate::engine::Inner;
use crate::remote_call::{Caller, configure_all};
use crate::remote_registry::key;
use crate::{EngineError, LapisEngine, Result};

/// Names the engine itself puts in `hostParams`, besides those of `RESERVED_PARAMS`.
pub(crate) const ENGINE_PARAMS: [&str; 1] = ["language"];

#[derive(Default)]
struct Held {
    /// What the host set, by the extension's id in lower case.
    params: HashMap<String, Map<String, Value>>,
    /// The host's language tag, once one is set.
    language: Option<String>,
}

impl Held {
    /// What a sidecar's `hostParams` holds: the host's members and the engine's `language`.
    fn for_sidecar(&self, extension_id: &str) -> Map<String, Value> {
        let mut params = self
            .params
            .get(&key(extension_id))
            .cloned()
            .unwrap_or_default();
        if let Some(tag) = &self.language {
            params.insert("language".to_owned(), Value::String(tag.clone()));
        }
        params
    }
}

/// The params of each extension, by its id in lower case, and the host's language. One
/// lock covers both and is held while a running process is told, so that the last
/// `hostParamsChanged` a process gets always equals what is stored. `Debug` shows only the
/// ids.
#[derive(Default)]
pub(crate) struct HostParams(Mutex<Held>);

impl fmt::Debug for HostParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let held = self.held();
        f.debug_list().entries(held.params.keys()).finish()
    }
}

impl HostParams {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the host set for the extension; empty when nothing was. Without `language`:
    /// this is what `configure` and `authorize` carry and what log scrubbing hides.
    pub(crate) fn get(&self, extension_id: &str) -> Map<String, Value> {
        self.held()
            .params
            .get(&key(extension_id))
            .cloned()
            .unwrap_or_default()
    }

    /// What `initialize.hostParams` and `hostParamsChanged.hostParams` carry: [`get`](Self::get)
    /// and the `language` member when a language is set.
    pub(crate) fn for_sidecar(&self, extension_id: &str) -> Map<String, Value> {
        self.held().for_sidecar(extension_id)
    }

    /// Remembers the language, telling nobody: for the open.
    pub(crate) fn set_language(&self, tag: Option<String>) {
        self.held().language = tag;
    }

    /// Stores the params and tells the running process of the extension, if any. Returns the
    /// `Remote` process that was told, which then needs its instances configured again.
    fn replace(
        &self,
        inner: &Inner,
        extension_id: &str,
        params: Map<String, Value>,
    ) -> Option<Arc<SidecarDaemon>> {
        let mut held = self.held();
        held.params.insert(key(extension_id), params);
        let told = host_params_changed_params(&held.for_sidecar(extension_id));
        if let Some(daemon) = inner.remotes.daemon(extension_id)
            && daemon.notify(HOST_PARAMS_CHANGED, &told)
        {
            return Some(daemon);
        }
        if let Some(daemon) = inner.services.daemon(extension_id) {
            // A `Service` has no instance to configure again.
            daemon.notify(HOST_PARAMS_CHANGED, &told);
        }
        None
    }

    /// Runs `write`, and when it says the language really changed to `tag`, remembers it and
    /// sends `hostParamsChanged` to every running `Remote` and `Service` process. A failed
    /// `write` changes nothing. Nothing restarts and no `configure` follows.
    pub(crate) fn change_language(
        &self,
        inner: &Inner,
        tag: &str,
        write: impl FnOnce() -> Result<bool>,
    ) -> Result<()> {
        let mut held = self.held();
        if !write()? {
            return Ok(());
        }
        held.language = Some(tag.to_owned());
        let daemons = inner
            .remotes
            .snapshot()
            .into_iter()
            .chain(inner.services.snapshot());
        for (id, daemon) in daemons {
            let told = host_params_changed_params(&held.for_sidecar(&id));
            daemon.notify(HOST_PARAMS_CHANGED, &told);
        }
        Ok(())
    }

    pub(crate) fn clear(&self) {
        self.held().params.clear();
    }
}

impl LapisEngine {
    /// Gives extension `extension_id` (any case) the host's own parameters, such as OAuth
    /// client ids, replacing whatever was set before. They are kept in memory only: never in
    /// records.db, a log, an event, an error or a DTO, and gone when the engine closes. Core
    /// never reads them. The extension need not be installed: any valid id is accepted, and
    /// the params are delivered when it is installed and started (since 0.1.0-beta.10).
    ///
    /// A process of the extension gets them in `initialize.hostParams` at every start, with
    /// the engine's `language` member beside them. For a `Remote` they are also members of
    /// every `configure` and `authorize` (without `language`). A call while the process runs
    /// sends the notification `hostParamsChanged` and, for a `Remote`, every instance's
    /// `configure` again; it never restarts the process. A `Service` gets
    /// `initialize.hostParams` and `hostParamsChanged`, and `extension_call` leaves its
    /// params alone. Errors: `extension.notFound` for an id that is no valid extension id;
    /// `sync.invalidRemoteConfig` (`data.paths`, like `/remoteId`) for a member named
    /// `remoteId`, `config`, `secrets`, `protocolVersion` or `language`.
    pub async fn set_extension_host_params(
        &self,
        extension_id: &str,
        params: Map<String, Value>,
    ) -> Result<()> {
        let id = extension_id.to_owned();
        self.run(|inner| async move {
            if !is_valid_extension_id(&id) {
                return Err(ExtensionError::NotFound(id).into());
            }
            let reserved: Vec<String> = RESERVED_PARAMS
                .iter()
                .chain(ENGINE_PARAMS.iter())
                .filter(|name| params.contains_key(**name))
                .map(|name| format!("/{name}"))
                .collect();
            if !reserved.is_empty() {
                let why = "those names are the host's own; host params may not use them";
                return Err(EngineError::invalid_remote_config(reserved, why));
            }
            let told = inner.remotes.host_params.replace(&inner, &id, params);
            if let Some(daemon) = told {
                // An instance the sidecar refuses shows it in its status.
                let _ = configure_all(&inner, &id, Caller::Daemon(&daemon)).await;
            }
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
#[path = "extension_host_params_tests.rs"]
mod tests;
