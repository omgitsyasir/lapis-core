//! Each extension's config, checked against its manifest's `configSchema`.

use serde_json::Value;

use crate::{EngineEvent, ExtensionConfigDto, LapisEngine, Result};

impl LapisEngine {
    /// The schema extension `id` (any case) declares, `null` when none, and its config: what
    /// is stored with the schema's defaults filled in, `{}` when there is nothing. Unknown id:
    /// `extension.notFound`.
    pub async fn extension_config(&self, id: &str) -> Result<ExtensionConfigDto> {
        let id = id.to_owned();
        self.blocking(move |inner| Ok(inner.manager.extension_config(&id)?.into()))
            .await
    }

    /// Replaces the config of extension `id` after checking it against its schema, then emits
    /// `extensionConfigChanged`. Errors: `extension.notFound`, `extension.noConfig` (it
    /// declares no schema), `extension.invalidConfig` (the message lists each failing JSON
    /// pointer, like `/port`); nothing is stored or emitted then.
    ///
    /// Fields with `format: "secret"` are stripped: they are never persisted to records.db or
    /// written to `config.json`. Secrets reach the extension through a setup call it answers
    /// itself (`extension_call`, P4), and the extension keeps them.
    pub async fn set_extension_config(&self, id: &str, value: Value) -> Result<()> {
        let id = id.to_owned();
        self.blocking(move |inner| {
            let id = inner.manager.set_extension_config(&id, &value)?;
            inner.publish(EngineEvent::ExtensionConfigChanged { id });
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
#[path = "extension_config_tests.rs"]
mod tests;
