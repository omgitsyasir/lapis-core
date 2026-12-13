//! What the usable extensions offer right now.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lapis_domain::{ConnectivityState, ExtensionKind, Permission};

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
    pub manifest_source: Vec<CapabilityDescriptor>,
    pub discover: Vec<CapabilityDescriptor>,
    pub save_sync: Vec<CapabilityDescriptor>,
    pub preset: Vec<CapabilityDescriptor>,
    pub metadata: Vec<CapabilityDescriptor>,
    pub companion: Vec<CapabilityDescriptor>,
    pub conflicts: Vec<CapabilityConflict>,
}

impl Registry {
    pub(crate) fn find(&self, key: &str) -> Option<&CapabilityDescriptor> {
        [
            &self.acquisition,
            &self.overlay,
            &self.manifest_source,
            &self.discover,
            &self.save_sync,
            &self.preset,
            &self.metadata,
            &self.companion,
        ]
        .into_iter()
        .flatten()
        .find(|d| d.key == key)
    }

    fn list_mut(&mut self, kind: ExtensionKind) -> &mut Vec<CapabilityDescriptor> {
        match kind {
            ExtensionKind::Acquisition => &mut self.acquisition,
            ExtensionKind::Overlay => &mut self.overlay,
            ExtensionKind::ManifestSource => &mut self.manifest_source,
            ExtensionKind::Discover => &mut self.discover,
            ExtensionKind::SaveSync => &mut self.save_sync,
            ExtensionKind::Preset => &mut self.preset,
            ExtensionKind::MetadataProvider => &mut self.metadata,
            ExtensionKind::Companion => &mut self.companion,
        }
    }
}

impl ExtensionManager {
    /// Only enabled, trusted packages that are still there. Ones asking for the `server`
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
            .filter(|s| s.verification == Verification::Trusted && s.package.folder.is_dir())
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
                let descriptor = CapabilityDescriptor {
                    extension_id: manifest.id.clone(),
                    version: manifest.version.clone(),
                    folder: package.folder.clone(),
                    key: key.clone(),
                    permissions: manifest.permissions.clone(),
                    entry_points: manifest.entry_points.clone(),
                };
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
