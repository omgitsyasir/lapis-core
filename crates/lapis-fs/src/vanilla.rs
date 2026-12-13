//! The layout of `.lapis-vanilla/` and its overlay manifests.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::OverlayManifest;

use crate::atomic::write_atomic;
use crate::error::at;
use crate::paths::{VANILLA_DIR, entry_metadata, is_excluded_root, read_dir, safe_relative_path};
use crate::{FsError, Result};

pub(crate) fn dir(root: &Path) -> PathBuf {
    root.join(VANILLA_DIR)
}

/// Originals of replaced files.
pub(crate) fn backups(root: &Path) -> PathBuf {
    dir(root).join("files")
}

/// The state before the change in progress.
pub(crate) fn rollback(root: &Path) -> PathBuf {
    dir(root).join("rollback")
}

pub(crate) fn staging(root: &Path) -> PathBuf {
    dir(root).join("staging")
}

/// Files that differed from what an overlay wrote, kept when it was removed.
pub(crate) fn drifted(root: &Path) -> PathBuf {
    dir(root).join("drifted")
}

pub(crate) fn journal_path(root: &Path) -> PathBuf {
    dir(root).join("journal.json")
}

pub(crate) fn tree_path(root: &Path) -> PathBuf {
    dir(root).join("tree.json")
}

pub(crate) fn manifest_path(root: &Path, provider: &str) -> PathBuf {
    dir(root).join(format!("overlay-{provider}.json"))
}

/// Creates `.lapis-vanilla/`; a link there would send writes elsewhere.
pub(crate) fn ensure_dir(root: &Path) -> Result<()> {
    check_dir(root)?;
    let path = dir(root);
    fs::create_dir_all(&path).map_err(at(&path))
}

/// Removes `files/` and then `.lapis-vanilla/` itself if nothing is kept in them. A folder
/// that holds anything stays, and one left behind does no harm, so nothing here fails.
pub(crate) fn remove_if_empty(root: &Path) {
    let _ = fs::remove_dir(backups(root));
    let _ = fs::remove_dir(dir(root));
}

pub(crate) fn check_dir(root: &Path) -> Result<()> {
    let folders = [
        dir(root),
        backups(root),
        rollback(root),
        staging(root),
        drifted(root),
    ];
    for path in folders {
        if entry_metadata(&path)?.is_some_and(|m| m.file_type().is_symlink()) {
            return Err(FsError::Symlink(path));
        }
    }
    Ok(())
}

pub(crate) fn valid_provider(provider: &str) -> bool {
    !provider.is_empty()
        && provider
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

/// Every overlay manifest, by provider. Strip deletes what these list, so a bad one is
/// an error and not skipped.
pub(crate) fn load_manifests(root: &Path) -> Result<Vec<OverlayManifest>> {
    check_dir(root)?;
    let folder = dir(root);
    if entry_metadata(&folder)?.is_none() {
        return Ok(Vec::new());
    }
    let mut manifests = Vec::new();
    let mut paths = HashSet::new();
    for entry in read_dir(&folder)? {
        let Some(provider) = entry
            .name
            .to_str()
            .and_then(|n| n.strip_prefix("overlay-")?.strip_suffix(".json"))
        else {
            continue;
        };
        let manifest = read_manifest(&entry.path, provider)?;
        for record in &manifest.files {
            if !paths.insert(record.path.to_lowercase()) {
                let reason = format!("'{}' is listed twice", record.path);
                return Err(invalid(&entry.path, reason));
            }
        }
        manifests.push(manifest);
    }
    Ok(manifests)
}

fn read_manifest(path: &Path, provider: &str) -> Result<OverlayManifest> {
    let bytes = fs::read(path).map_err(at(path))?;
    let manifest: OverlayManifest =
        serde_json::from_slice(&bytes).map_err(|e| invalid(path, e.to_string()))?;
    if manifest.schema != OverlayManifest::SCHEMA {
        return Err(invalid(path, format!("schema {}", manifest.schema)));
    }
    if manifest.provider != provider || !valid_provider(provider) {
        let reason = "provider does not match the file name".to_owned();
        return Err(invalid(path, reason));
    }
    let hex = |h: &str| h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    for record in &manifest.files {
        let first = record.path.split('/').next().unwrap_or_default();
        let safe = safe_relative_path(&record.path).is_ok_and(|p| p == record.path)
            && !is_excluded_root(first);
        let original = record.original_blake3.as_deref();
        let complete =
            !record.replaced || (record.original_size.is_some() && original.is_some_and(hex));
        if !safe || !complete || !hex(&record.blake3) {
            return Err(invalid(path, format!("bad record for '{}'", record.path)));
        }
    }
    Ok(manifest)
}

pub(crate) fn manifest_json(path: &Path, manifest: &OverlayManifest) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(manifest).map_err(|e| invalid(path, e.to_string()))
}

pub(crate) fn write_manifest(root: &Path, manifest: &OverlayManifest) -> Result<()> {
    let path = manifest_path(root, &manifest.provider);
    write_atomic(&path, &manifest_json(&path, manifest)?)
}

pub(crate) fn invalid(path: &Path, reason: String) -> FsError {
    FsError::InvalidManifest {
        path: path.to_path_buf(),
        reason,
    }
}
