//! Building signed and unsigned packages in temporary folders.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, TimeZone, Utc};
use ed25519_dalek::{Signer, SigningKey};
use lapis_domain::{
    ExtensionFile, ExtensionKind, ExtensionManifest, InstalledExtension, Os, OverlayRules,
    Permission, ReplaceRule, TrustedPublisher,
};
use lapis_store::Store;
use tempfile::TempDir;

use crate::{ExtensionManager, MANIFEST_NAME, canonical_bytes};

pub(crate) const PRESET_FILES: &[(&str, &[u8])] = &[("data/saves.json", b"{}")];
pub(crate) const PACK_FILES: &[(&str, &[u8])] = &[("files/steam_api64.dll", b"emulator")];

pub(crate) fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

pub(crate) fn publisher() -> TrustedPublisher {
    TrustedPublisher {
        key: STANDARD.encode(signing_key().verifying_key().as_bytes()),
        name: "Tester".into(),
        added_at: at(0),
    }
}

/// A manifest for the given files; their sizes and hashes are filled in.
pub(crate) fn manifest(
    id: &str,
    kind: ExtensionKind,
    files: &[(&str, &[u8])],
) -> ExtensionManifest {
    ExtensionManifest {
        schema_version: 1,
        id: id.into(),
        version: "1.0.0".into(),
        kind,
        display_name: id.into(),
        files: files
            .iter()
            .map(|(path, bytes)| ExtensionFile {
                path: (*path).into(),
                size: bytes.len() as u64,
                blake3: lapis_fs::hash_bytes(bytes),
            })
            .collect(),
        entry_points: Vec::new(),
        platforms: Vec::new(),
        publisher_key: None,
        signature: None,
        provides: Vec::new(),
        permissions: Vec::new(),
        overlay: None,
    }
}

pub(crate) fn sign(manifest: &mut ExtensionManifest) {
    manifest.publisher_key = Some(publisher().key);
    let signature = signing_key().sign(&canonical_bytes(manifest));
    manifest.signature = Some(STANDARD.encode(signature.to_bytes()));
}

pub(crate) fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Writes the package under `root` and returns its version folder.
pub(crate) fn install(
    root: &Path,
    manifest: &ExtensionManifest,
    files: &[(&str, &[u8])],
) -> PathBuf {
    let folder = root.join(&manifest.id).join(&manifest.version);
    for (path, bytes) in files {
        write(&folder.join(path), bytes);
    }
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec_pretty(manifest).unwrap(),
    );
    folder
}

/// A data-only package.
pub(crate) fn preset(id: &str) -> ExtensionManifest {
    let mut preset = manifest(id, ExtensionKind::Preset, PRESET_FILES);
    preset.provides = vec![format!("preset:{}", id.to_lowercase())];
    preset
}

/// A signed (so executable) overlay pack replacing `steam_api64.dll`.
pub(crate) fn pack(id: &str, version: &str) -> ExtensionManifest {
    let mut pack = manifest(id, ExtensionKind::Overlay, PACK_FILES);
    pack.version = version.into();
    pack.provides = vec!["overlay:steam".into()];
    pack.permissions = vec![Permission::GameFiles];
    pack.overlay = Some(OverlayRules {
        replace: vec![ReplaceRule {
            target: "steam_api64.dll".into(),
            source: "files/steam_api64.dll".into(),
        }],
    });
    sign(&mut pack);
    pack
}

pub(crate) struct Fixture {
    pub dir: TempDir,
    pub root: PathBuf,
    pub manager: ExtensionManager,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("extensions");
        let store = Arc::new(Store::open_in_memory().unwrap());
        let manager = ExtensionManager::new(store, vec![root.clone()], Os::Windows);
        Self { dir, root, manager }
    }

    pub fn reload(&self) {
        self.manager.reload(at(1)).unwrap();
    }

    pub fn record(&self, id: &str) -> InstalledExtension {
        self.manager.record(id).unwrap()
    }

    /// The recorded reasons against `id`.
    pub fn reasons(&self, id: &str) -> String {
        self.manager
            .errors()
            .unwrap()
            .into_iter()
            .filter(|e| e.extension_id.as_deref() == Some(id))
            .map(|e| e.message)
            .collect()
    }

    /// Trusts the publisher, approves and enables `id@version` after a reload.
    pub fn enable(&self, id: &str, version: &str) {
        self.manager.trust_publisher(&publisher()).unwrap();
        self.manager.approve(id, version, at(2)).unwrap();
        self.manager.set_enabled(id, true).unwrap();
    }
}
