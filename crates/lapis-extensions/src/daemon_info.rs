//! What the manifest of a `Remote` or `Service` extension says about its process, read
//! without running anything.

use lapis_domain::{ExtensionKind, Permission, ServiceStart};

use crate::{DaemonKind, ExtensionError, ExtensionManager, Result};

/// A `Remote` or `Service` extension as the last reload found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonInfo {
    /// The id as recorded (its own case).
    pub extension_id: String,
    pub display_name: String,
    pub kind: DaemonKind,
    pub enabled: bool,
    /// When a `Service` starts; `None` for a `Remote`.
    pub service_start: Option<ServiceStart>,
    /// `service.events` of a `Service`; empty for a `Remote`.
    pub service_events: Vec<String>,
    /// Whether the manifest lists the `library` permission (Since 0.1.0-beta.10): it gates
    /// event delivery and the requests of a `Service`.
    pub library: bool,
    /// Whether the manifest lists the `friends` permission (Since 0.1.0-beta.12): a `Service`
    /// with it is a friend transport.
    pub friends: bool,
}

impl ExtensionManager {
    /// The process facts of extension `id` (any case). Fails with
    /// [`ExtensionError::NotFound`] when there is no such extension,
    /// [`ExtensionError::NotADaemon`] unless it is of kind `Remote` or `Service`, and
    /// [`ExtensionError::NotUsable`] when its package did not load.
    pub fn daemon_info(&self, id: &str) -> Result<DaemonInfo> {
        let state = self.lock();
        let record = self.record(id)?;
        let kind = match record.kind {
            ExtensionKind::Remote => DaemonKind::Remote,
            ExtensionKind::Service => DaemonKind::Service,
            _ => return Err(ExtensionError::NotADaemon(record.id)),
        };
        let loaded = state
            .as_ref()
            .and_then(|scan| scan.find(&record.id))
            .map(|scanned| &scanned.package.manifest);
        let Some(manifest) = loaded else {
            return Err(ExtensionError::NotUsable {
                id: record.id,
                reason: "its package was not found by the last reload".into(),
            });
        };
        Ok(DaemonInfo {
            service_start: manifest.service_start(),
            service_events: manifest.service_events(),
            library: manifest.permissions.contains(&Permission::Library),
            friends: manifest.permissions.contains(&Permission::Friends),
            extension_id: record.id,
            display_name: record.display_name,
            kind,
            enabled: record.enabled,
        })
    }

    /// Every installed `Service` whose package loaded, enabled or not, sorted by id.
    pub fn services(&self) -> Vec<DaemonInfo> {
        let state = self.lock();
        let Some(scan) = state.as_ref() else {
            return Vec::new();
        };
        let enabled = self.list().unwrap_or_default();
        let mut found: Vec<DaemonInfo> = scan
            .packages
            .iter()
            .map(|scanned| &scanned.package.manifest)
            .filter(|manifest| manifest.kind == ExtensionKind::Service)
            .filter_map(|manifest| {
                let record = enabled
                    .iter()
                    .find(|r| r.id.eq_ignore_ascii_case(&manifest.id))?;
                Some(DaemonInfo {
                    extension_id: record.id.clone(),
                    display_name: record.display_name.clone(),
                    kind: DaemonKind::Service,
                    enabled: record.enabled,
                    service_start: manifest.service_start(),
                    service_events: manifest.service_events(),
                    library: manifest.permissions.contains(&Permission::Library),
                    friends: manifest.permissions.contains(&Permission::Friends),
                })
            })
            .collect();
        found.sort_by_key(|info| info.extension_id.to_lowercase());
        found
    }
}

#[cfg(test)]
#[path = "daemon_info_tests.rs"]
mod tests;
