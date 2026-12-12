//! Loading, trusting and enabling extensions. None of this runs an extension's code.

use chrono::Utc;
use lapis_domain::TrustedPublisher;

use crate::diagnostics::extension_entries;
use crate::engine::Inner;
use crate::{EngineEvent, ExtensionsOverview, LapisEngine, RegistryDto, Result};

impl LapisEngine {
    /// Scans the extension folders again.
    pub async fn reload(&self) -> Result<()> {
        self.change(|inner| {
            inner.manager.reload(Utc::now())?;
            if let Ok(errors) = inner.manager.errors() {
                inner.log.write(extension_entries(&errors));
            }
            Ok(())
        })
        .await
    }

    /// The recorded extensions, why any failed, and whose signatures count.
    pub async fn extensions(&self) -> Result<ExtensionsOverview> {
        self.blocking(|inner| {
            Ok(ExtensionsOverview {
                extensions: inner.manager.list()?,
                errors: inner.manager.errors()?,
                publishers: inner.store.trusted_publishers()?,
            })
        })
        .await
    }

    /// What the usable extensions offer right now.
    pub async fn registry(&self) -> Result<RegistryDto> {
        self.blocking(|inner| {
            let connectivity = inner.connectivity.borrow().clone();
            Ok(inner.manager.registry(&connectivity)?.into())
        })
        .await
    }

    /// Lets this exact build run once it is enabled.
    pub async fn approve(&self, id: &str, version: &str) -> Result<()> {
        let (id, version) = (id.to_owned(), version.to_owned());
        self.change(move |inner| Ok(inner.manager.approve(&id, &version, Utc::now())?))
            .await
    }

    pub async fn revoke_approval(&self, id: &str, version: &str) -> Result<bool> {
        let (id, version) = (id.to_owned(), version.to_owned());
        self.change(move |inner| Ok(inner.manager.revoke_approval(&id, &version)?))
            .await
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let id = id.to_owned();
        self.change(move |inner| Ok(inner.manager.set_enabled(&id, enabled)?))
            .await
    }

    /// Adds or renames a publisher by its base64 ed25519 public key.
    pub async fn trust_publisher(&self, key: &str, name: &str) -> Result<()> {
        let publisher = TrustedPublisher {
            key: key.to_owned(),
            name: name.to_owned(),
            added_at: Utc::now(),
        };
        self.change(move |inner| Ok(inner.manager.trust_publisher(&publisher)?))
            .await
    }

    pub async fn untrust_publisher(&self, key: &str) -> Result<bool> {
        let key = key.to_owned();
        self.change(move |inner| Ok(inner.manager.untrust_publisher(&key)?))
            .await
    }

    async fn change<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.blocking(move |inner| {
            let value = work(inner)?;
            inner.publish(EngineEvent::ExtensionsChanged);
            Ok(value)
        })
        .await
    }
}
