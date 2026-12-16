//! Loading and enabling extensions. None of this runs an extension's code.

use chrono::Utc;
use lapis_domain::{ExtensionKind, ExtensionSource};
use lapis_extensions::ExtensionError;

use crate::diagnostics::extension_entries;
use crate::engine::Inner;
use crate::remote_open::{after_reload, remove_instances, start_extension, stop_extension};
use crate::services;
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
        .await?;
        // The processes of `Remote` extensions follow what is usable now.
        self.run(|inner| async move {
            after_reload(&inner).await;
            services::after_reload(&inner).await;
            Ok(())
        })
        .await
    }

    /// The recorded extensions, and why any failed.
    pub async fn extensions(&self) -> Result<ExtensionsOverview> {
        self.blocking(|inner| {
            Ok(ExtensionsOverview {
                extensions: inner.manager.list()?,
                errors: inner.manager.errors()?,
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

    /// Enabling checks the package's integrity again; an enabled, sound extension runs.
    /// Disabling a `Remote` or `Service` ends its process (a `Remote` also stops syncing with
    /// its instances); enabling a `Remote` with instances or a `Service` that starts at open
    /// starts it (a process that failed is started again).
    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let id = id.to_owned();
        let named = id.clone();
        self.change(move |inner| Ok(inner.manager.set_enabled(&named, enabled)?))
            .await?;
        self.run(|inner| async move {
            match enabled {
                true => {
                    drop(start_extension(&inner, &id).await);
                    services::enable(&inner, &id).await;
                }
                false => {
                    stop_extension(&inner, &id).await;
                    services::stop_extension(&inner, &id).await;
                }
            }
            Ok(())
        })
        .await
    }

    /// Removes an extension's package and record; its data folder is kept. Refused for a
    /// bundled one (`extension.bundled`: disable it instead), and while it is in use
    /// (`extension.inUse`): a sidecar of it is running, or it is an overlay or companion and a
    /// game is running.
    pub async fn uninstall_extension(&self, id: &str) -> Result<()> {
        let named = id.to_owned();
        let record = self
            .blocking(move |inner| {
                let record = inner
                    .manager
                    .list()?
                    .into_iter()
                    .find(|r| r.id.eq_ignore_ascii_case(&named))
                    .ok_or_else(|| ExtensionError::NotFound(named.clone()))?;
                if record.source == ExtensionSource::Bundled {
                    return Err(ExtensionError::Bundled(record.id).into());
                }
                Ok(record)
            })
            .await?;
        if record.kind == ExtensionKind::Remote {
            // Its process would count as in use, and its instances go with the package.
            let id = record.id.clone();
            self.run(|inner| async move { remove_instances(&inner, &id).await })
                .await?;
        }
        if record.kind == ExtensionKind::Service {
            let id = record.id.clone();
            self.run(|inner| async move {
                services::stop_extension(&inner, &id).await;
                Ok(())
            })
            .await?;
        }
        self.change(move |inner| {
            let beside_games = matches!(
                record.kind,
                ExtensionKind::Overlay | ExtensionKind::Companion
            );
            let in_use = inner.sidecars.is_running(&record.id)
                || (beside_games && inner.store.games()?.iter().any(|g| g.state.is_running()));
            if in_use {
                return Err(ExtensionError::InUse(record.id).into());
            }
            inner.manager.uninstall(&record.id, Utc::now())?;
            Ok(())
        })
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
