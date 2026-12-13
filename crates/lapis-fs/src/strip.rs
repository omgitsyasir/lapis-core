//! Removing overlays, and recovery. A strip rolls forward: rerunning it is always safe.

use std::path::Path;

use lapis_domain::{OverlayFileRecord, OverlayManifest, ProtectionInfo, TreeEntry};

use crate::atomic::{copy_atomic, remove_file_if_exists, rename_over};
use crate::journal::{self, Journal, drift_path, remove_backup};
use crate::paths::{entry_metadata, prune_empty, reject_links, require_root};
use crate::tree::stream_root;
use crate::vanilla::{self, backups, load_manifests};
use crate::{FsError, Result, fault_point, hash_file, inspect_protection};

/// Finishes or undoes whatever an interrupted apply or strip left. Returns whether there
/// was anything to do.
pub fn recover_overlay(root: &Path) -> Result<bool> {
    require_root(root)?;
    vanilla::check_dir(root)?;
    match journal::read(root)? {
        None => {
            journal::clear_work(root)?;
            Ok(false)
        }
        Some(Journal::Apply(apply)) => {
            journal::undo(root, &apply)?;
            Ok(true)
        }
        Some(Journal::Strip {
            provider,
            retired_backups,
        }) => {
            strip_one(root, &provider, retired_backups)?;
            Ok(true)
        }
    }
}

/// Puts back what one provider's overlay replaced and removes what it added.
pub fn strip_overlay(root: &Path, provider: &str) -> Result<()> {
    recover_overlay(root)?;
    strip_one(root, provider, Vec::new())
}

pub fn strip_all(root: &Path) -> Result<()> {
    recover_overlay(root)?;
    let mut incomplete = Vec::new();
    for manifest in load_manifests(root)? {
        match strip_one(root, &manifest.provider, Vec::new()) {
            Err(FsError::StripIncomplete { paths }) => incomplete.extend(paths),
            other => other?,
        }
    }
    if incomplete.is_empty() {
        Ok(())
    } else {
        Err(FsError::StripIncomplete { paths: incomplete })
    }
}

/// Strips every overlay when the game turns out to be protected. Returns whether it did.
pub fn enforce_overlay_guard(root: &Path, metadata: &ProtectionInfo) -> Result<bool> {
    recover_overlay(root)?;
    if load_manifests(root)?.is_empty() {
        return Ok(false);
    }
    let blocked = metadata.blocks_automatic_overlay()
        || metadata
            .merge(&inspect_protection(root)?)
            .blocks_automatic_overlay();
    if blocked {
        strip_all(root)?;
    }
    Ok(blocked)
}

/// `overlay:blake3:{hex}` over the overlay's own files.
pub fn overlay_tree_hash(manifest: &OverlayManifest) -> String {
    let entries: Vec<TreeEntry> = manifest
        .files
        .iter()
        .map(|r| TreeEntry {
            path: r.path.clone(),
            size: r.size,
            blake3: r.blake3.clone(),
        })
        .collect();
    let root = stream_root("lapis-overlay-v1\n", entries.iter());
    format!("overlay:blake3:{root}")
}

/// `retired` holds backups an interrupted run had already finished with.
fn strip_one(root: &Path, provider: &str, mut retired: Vec<String>) -> Result<()> {
    let manifest = load_manifests(root)?
        .into_iter()
        .find(|m| m.provider == provider);
    let mut remaining = Vec::new();
    if let Some(manifest) = &manifest {
        for record in &manifest.files {
            reject_links(root, &record.path)?;
        }
        write_journal(root, provider, &retired)?;
        for (index, record) in manifest.files.iter().enumerate() {
            if !revert(root, record)? {
                remaining.push(record.clone());
            } else if record.replaced {
                retired.push(record.path.clone());
            }
            fault_point::reached(fault_point::Point::Stripped(index + 1))?;
        }
        write_journal(root, provider, &retired)?;
        if remaining.is_empty() {
            remove_file_if_exists(&vanilla::manifest_path(root, provider))?;
        } else {
            vanilla::write_manifest(
                root,
                &OverlayManifest {
                    files: remaining.clone(),
                    ..manifest.clone()
                },
            )?;
        }
    }

    let referenced: Vec<String> = load_manifests(root)?
        .iter()
        .flat_map(|m| &m.files)
        .filter(|r| r.replaced)
        .map(|r| r.path.to_lowercase())
        .collect();
    for path in retired {
        if !referenced.contains(&path.to_lowercase()) {
            remove_backup(root, &path)?;
        }
    }
    journal::remove(root)?;
    vanilla::remove_if_empty(root);

    if remaining.is_empty() {
        Ok(())
    } else {
        Err(FsError::StripIncomplete {
            paths: remaining.into_iter().map(|r| r.path).collect(),
        })
    }
}

fn write_journal(root: &Path, provider: &str, retired: &[String]) -> Result<()> {
    journal::write(
        root,
        &Journal::Strip {
            provider: provider.to_owned(),
            retired_backups: retired.to_vec(),
        },
    )
}

/// `false` when the original can't be restored, in which case the file is left alone.
fn revert(root: &Path, record: &OverlayFileRecord) -> Result<bool> {
    let target = root.join(&record.path);
    let current = match entry_metadata(&target)? {
        None => None,
        Some(metadata) if metadata.is_file() => Some(hash_file(&target)?.1),
        Some(_) => return Ok(false),
    };
    let drifted = current.as_ref().is_some_and(|c| *c != record.blake3);

    if record.replaced {
        if current.is_some() && current == record.original_blake3 {
            return Ok(true);
        }
        let backup = backups(root).join(&record.path);
        let intact = entry_metadata(&backup)?.is_some_and(|m| m.is_file())
            && Some(hash_file(&backup)?.1) == record.original_blake3;
        if !intact {
            return Ok(false);
        }
        if drifted {
            rename_over(&target, &drift_path(root, &record.path)?)?;
        }
        copy_atomic(&backup, &target)?;
    } else {
        if drifted {
            rename_over(&target, &drift_path(root, &record.path)?)?;
        } else {
            remove_file_if_exists(&target)?;
        }
        prune_empty(root, &record.path);
    }
    Ok(true)
}

#[cfg(test)]
#[path = "strip_tests.rs"]
mod tests;
