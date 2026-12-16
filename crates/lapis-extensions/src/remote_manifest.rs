//! What the manifest of a `Remote` extension says, read without running anything.

use lapis_domain::{ExtensionKind, RemoteManifest};

use crate::{ExtensionError, ExtensionManager, Result};

/// A `Remote` extension as the last reload found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteInfo {
    /// The id as recorded (its own case).
    pub extension_id: String,
    pub display_name: String,
    pub enabled: bool,
    pub manifest: RemoteManifest,
}

impl ExtensionManager {
    /// The `remote` section of extension `id` (any case). Fails with
    /// [`ExtensionError::NotARemote`] unless the loaded package is of kind `Remote`, and with
    /// [`ExtensionError::NotFound`] when there is no such extension.
    pub fn remote_info(&self, id: &str) -> Result<RemoteInfo> {
        let state = self.lock();
        let record = self.record(id)?;
        let package = state
            .as_ref()
            .and_then(|scan| scan.find(&record.id))
            .map(|scanned| &scanned.package.manifest);
        let Some(manifest) = package else {
            return Err(ExtensionError::NotUsable {
                id: record.id,
                reason: "its package was not found by the last reload".into(),
            });
        };
        let remote = manifest
            .remote
            .clone()
            .filter(|_| manifest.kind == ExtensionKind::Remote);
        let Some(manifest) = remote else {
            return Err(ExtensionError::NotARemote(record.id));
        };
        Ok(RemoteInfo {
            extension_id: record.id,
            display_name: record.display_name,
            enabled: record.enabled,
            manifest,
        })
    }
}

#[cfg(test)]
#[path = "remote_manifest_tests.rs"]
mod tests;
