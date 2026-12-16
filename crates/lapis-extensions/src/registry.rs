//! What the usable extensions offer right now.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lapis_domain::{ConnectivityState, ExtensionKind, OverlayRole, Permission};

use crate::reconcile::{Scan, same_id};
use crate::verify::Verification;
use crate::{ExtensionManager, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityDescriptor {
    pub extension_id: String,
    pub version: String,
    /// The package's version folder.
    pub folder: PathBuf,
    /// `<kind prefix>:<key>`.
    pub key: String,
    pub permissions: Vec<Permission>,
    /// Relative to `folder`.
    pub entry_points: Vec<String>,
    /// An overlay pack's role (`Patch` when its manifest names none); `None` for other kinds.
    pub overlay_role: Option<OverlayRole>,
    /// The canonical-id namespace an overlay pack declares it emulates; never interpreted.
    pub emulates: Option<String>,
    /// Whether an overlay pack runs a `prepare` step before launch; `None` for other kinds.
    pub prepare: Option<bool>,
    /// Whether a failed `prepare` only warns; `None` for other kinds.
    pub prepare_optional: Option<bool>,
}

/// Two extensions claimed one key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityConflict {
    pub key: String,
    pub winner: String,
    pub ignored: String,
}

/// Capabilities by kind, each list sorted by key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    pub acquisition: Vec<CapabilityDescriptor>,
    pub overlay: Vec<CapabilityDescriptor>,
    pub metadata: Vec<CapabilityDescriptor>,
    pub companion: Vec<CapabilityDescriptor>,
    /// Listed, not run yet.
    pub remote: Vec<CapabilityDescriptor>,
    /// Listed, not run yet.
    pub service: Vec<CapabilityDescriptor>,
    pub conflicts: Vec<CapabilityConflict>,
}

impl Registry {
    pub(crate) fn find(&self, key: &str) -> Option<&CapabilityDescriptor> {
        [
            &self.acquisition,
            &self.overlay,
            &self.metadata,
            &self.companion,
            &self.remote,
            &self.service,
        ]
        .into_iter()
        .flatten()
        .find(|d| d.key == key)
    }

    fn list_mut(&mut self, kind: ExtensionKind) -> &mut Vec<CapabilityDescriptor> {
        match kind {
            ExtensionKind::Acquisition => &mut self.acquisition,
            ExtensionKind::Overlay => &mut self.overlay,
            ExtensionKind::MetadataProvider => &mut self.metadata,
            ExtensionKind::Companion => &mut self.companion,
            ExtensionKind::Remote => &mut self.remote,
            ExtensionKind::Service => &mut self.service,
        }
    }
}

impl ExtensionManager {
    /// Only enabled, sound packages that are still there. Ones asking for the `server`
    /// permission are left out while the server can't be reached; nothing else depends on
    /// connectivity.
    pub fn registry(&self, connectivity: &ConnectivityState) -> Result<Registry> {
        self.registry_locked(self.lock().as_ref(), connectivity)
    }

    /// [`registry`](Self::registry) for a caller that already holds the scan lock.
    pub(crate) fn registry_locked(
        &self,
        scan: Option<&Scan>,
        connectivity: &ConnectivityState,
    ) -> Result<Registry> {
        let mut registry = Registry::default();
        let Some(scan) = scan else {
            return Ok(registry);
        };
        let records = self.list()?;

        let mut usable: Vec<_> = scan
            .packages
            .iter()
            .filter(|s| s.verification == Verification::Sound && s.package.folder.is_dir())
            .map(|s| &s.package)
            .filter(|p| {
                records
                    .iter()
                    .any(|r| r.enabled && same_id(&r.id, &p.manifest.id))
            })
            .filter(|p| {
                connectivity.server_online()
                    || !p.manifest.permissions.contains(&Permission::Server)
            })
            .collect();
        // The lowest id claims a key first.
        usable.sort_by_key(|p| p.manifest.id.to_lowercase());

        let mut claimed: BTreeMap<&str, (ExtensionKind, CapabilityDescriptor)> = BTreeMap::new();
        for package in usable {
            let manifest = &package.manifest;
            for key in &manifest.provides {
                if let Some((_, winner)) = claimed.get(key.as_str()) {
                    registry.conflicts.push(CapabilityConflict {
                        key: key.clone(),
                        winner: winner.extension_id.clone(),
                        ignored: manifest.id.clone(),
                    });
                    continue;
                }
                let mut descriptor = CapabilityDescriptor {
                    extension_id: manifest.id.clone(),
                    version: manifest.version.clone(),
                    folder: package.folder.clone(),
                    key: key.clone(),
                    permissions: manifest.permissions.clone(),
                    entry_points: manifest.entry_points.clone(),
                    overlay_role: None,
                    emulates: None,
                    prepare: None,
                    prepare_optional: None,
                };
                if manifest.kind == ExtensionKind::Overlay {
                    let rules = manifest.overlay.as_ref();
                    descriptor.overlay_role = Some(rules.map(|r| r.role).unwrap_or_default());
                    descriptor.emulates = rules.and_then(|r| r.emulates.clone());
                    descriptor.prepare = Some(rules.is_some_and(|r| r.prepare));
                    descriptor.prepare_optional = Some(rules.is_some_and(|r| r.prepare_optional));
                }
                claimed.insert(key, (manifest.kind, descriptor));
            }
        }
        for (kind, descriptor) in claimed.into_values() {
            registry.list_mut(kind).push(descriptor);
        }
        Ok(registry)
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
