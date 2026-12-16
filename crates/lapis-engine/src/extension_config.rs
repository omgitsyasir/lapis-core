//! Each extension's config, checked against its manifest's `configSchema`.

use serde_json::Value;

use crate::remote_open::restart_if_running;
use crate::{EngineEvent, ExtensionConfigDto, LapisEngine, Result};

impl LapisEngine {
    /// The schema extension `id` (any case) declares, `null` when none, and its config: what
    /// is stored with the schema's defaults filled in, `{}` when there is nothing. Secret
    /// values are never returned: `secretsSet` lists the JSON pointers of those stored in the
    /// keychain. When the keychain can't be read it still answers, with `secretsSet: []` and
    /// `secretStoreAvailable: false`. Unknown id: `extension.notFound`.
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
    /// Fields with `format: "secret"` go to the OS keychain (`EngineConfig::secret_store`),
    /// never to records.db or a file: a string sets the secret, `null` clears it, and an
    /// absent field leaves it as it is. A call that sets or clears a secret while the
    /// keychain can't be used fails with `extension.secretStoreUnavailable` and changes
    /// nothing. Sidecars and companions get the stored secrets in `LAPIS_EXTENSION_SECRETS`.
    /// The long-lived process of a `Remote` or `Service` extension starts over (`shutdown`,
    /// `initialize`, and for a `Remote` every `configure`).
    ///
    /// Since 0.1.0-beta.10 the non-secret keys sync (`extensionConfig` ops): the new value is
    /// compared with the stored one per top-level key and only added, changed or removed keys
    /// write an op. A key re-sent unchanged is not checked, so a value merged from a newer
    /// version can be sent back as it is. A config merged from another device that changes
    /// the stored one emits `extensionConfigChanged` and restarts the process the same way.
    pub async fn set_extension_config(&self, id: &str, value: Value) -> Result<()> {
        let id = id.to_owned();
        let id = self
            .blocking(move |inner| {
                let id = inner.manager.set_extension_config(&id, &value)?;
                inner.remotes.forget_secrets(&id);
                inner.publish(EngineEvent::ExtensionConfigChanged { id: id.clone() });
                Ok(id)
            })
            .await?;
        // A `Remote`'s process reads its config and secrets at start: it starts over.
        self.run(|inner| async move {
            restart_if_running(&inner, &id).await;
            crate::services::restart_if_running(&inner, &id);
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
#[path = "extension_config_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "extension_secrets_tests.rs"]
mod secrets_tests;
