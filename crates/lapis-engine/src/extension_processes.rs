//! The state of every long-lived process now, for a host that starts after they did
//! (`extensionProcessChanged` says what changes from then on).

use lapis_domain::ExtensionKind;

use crate::extension_process_dto::ExtensionProcessDto;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The process of every `Remote` and `Service` extension that has one now, with its state:
    /// the same facts `extensionProcessChanged` carries, for a host that was not listening.
    /// An extension whose process was never started (disabled, `demand` and not yet called,
    /// a `Remote` with no instance) has no entry. Sorted by id.
    pub async fn extension_processes(&self) -> Result<Vec<ExtensionProcessDto>> {
        self.blocking(|inner| {
            let records = inner.manager.list().unwrap_or_default();
            let remotes = inner.remotes.snapshot();
            let services = inner.services.snapshot();
            let all = remotes
                .into_iter()
                .map(|(name, daemon)| (ExtensionKind::Remote, name, daemon))
                .chain(
                    services
                        .into_iter()
                        .map(|(name, daemon)| (ExtensionKind::Service, name, daemon)),
                );
            let mut found: Vec<ExtensionProcessDto> = all
                .map(|(kind, name, daemon)| {
                    let id = records
                        .iter()
                        .find(|r| r.id.to_lowercase() == name)
                        .map_or(name.clone(), |r| r.id.clone());
                    ExtensionProcessDto {
                        message: inner.services.message_of(&name),
                        state: daemon.state(),
                        restarts: daemon.restarts(),
                        id,
                        kind,
                    }
                })
                .collect();
            found.sort_by_key(|p| p.id.to_lowercase());
            Ok(found)
        })
        .await
    }
}
