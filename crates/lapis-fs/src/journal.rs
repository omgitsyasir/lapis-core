//! The write-ahead journal and the journaled swap an overlay is applied with.
//!
//! The commit point is the rename of the staged manifest into place: while
//! `staging/manifest.json` exists, the change can still be undone.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::OverlayManifest;
use serde::{Deserialize, Serialize};

use crate::atomic::{
    copy_atomic, remove_dir_if_exists, remove_file_if_exists, rename_over, write_atomic,
};
use crate::error::at;
use crate::paths::{entry_metadata, prune_empty, safe_relative_path};
use crate::vanilla::{self, backups, drifted, invalid, rollback, staging};
use crate::{Result, fault_point};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    /// Targets are untouched.
    BackingUp,
    Swapping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Move the staged file into place.
    Install,
    /// Put the original back: the new version no longer ships this file.
    Restore,
    /// Remove a file an earlier version added.
    Delete,
}

#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub path: String,
    pub action: Action,
    pub existed: bool,
    /// This change creates the backup of the original.
    pub new_backup: bool,
    /// The file differs from what the earlier version wrote.
    pub drifted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Target {
    pub path: String,
    pub existed: bool,
    pub new_backup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplyJournal {
    pub phase: Phase,
    pub targets: Vec<Target>,
    /// Folders the swap creates.
    pub new_dirs: Vec<String>,
    /// Backups that are no longer needed once committed.
    pub retired_backups: Vec<String>,
    pub previous: Option<OverlayManifest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
pub(crate) enum Journal {
    Apply(ApplyJournal),
    #[serde(rename_all = "camelCase")]
    Strip {
        provider: String,
        retired_backups: Vec<String>,
    },
}

pub(crate) fn staged_files(root: &Path) -> PathBuf {
    staging(root).join("files")
}

pub(crate) fn staged_manifest(root: &Path) -> PathBuf {
    staging(root).join("manifest.json")
}

pub(crate) fn write(root: &Path, journal: &Journal) -> Result<()> {
    let path = vanilla::journal_path(root);
    let json = serde_json::to_vec_pretty(journal).map_err(|e| invalid(&path, e.to_string()))?;
    write_atomic(&path, &json)
}

pub(crate) fn read(root: &Path) -> Result<Option<Journal>> {
    let path = vanilla::journal_path(root);
    if entry_metadata(&path)?.is_none() {
        return Ok(None);
    }
    let bytes = fs::read(&path).map_err(at(&path))?;
    let journal: Journal =
        serde_json::from_slice(&bytes).map_err(|e| invalid(&path, e.to_string()))?;
    let paths: Vec<&String> = match &journal {
        Journal::Apply(apply) => apply
            .targets
            .iter()
            .map(|t| &t.path)
            .chain(&apply.new_dirs)
            .chain(&apply.retired_backups)
            .collect(),
        Journal::Strip {
            retired_backups, ..
        } => retired_backups.iter().collect(),
    };
    for relative in paths {
        safe_relative_path(relative)?;
    }
    Ok(Some(journal))
}

pub(crate) fn remove(root: &Path) -> Result<()> {
    remove_file_if_exists(&vanilla::journal_path(root))
}

pub(crate) fn clear_work(root: &Path) -> Result<()> {
    remove_dir_if_exists(&staging(root))?;
    remove_dir_if_exists(&rollback(root))
}

pub(crate) fn remove_backup(root: &Path, relative: &str) -> Result<()> {
    let folder = backups(root);
    remove_file_if_exists(&folder.join(relative))?;
    prune_empty(&folder, relative);
    Ok(())
}

/// The folders the changes are about to create.
pub(crate) fn missing_folders(root: &Path, changes: &[Change]) -> Result<Vec<String>> {
    let mut missing = Vec::new();
    for change in changes {
        for (end, _) in change.path.match_indices('/') {
            let folder = &change.path[..end];
            if entry_metadata(&root.join(folder))?.is_none() && !missing.iter().any(|m| m == folder)
            {
                missing.push(folder.to_owned());
            }
        }
    }
    Ok(missing)
}

/// A free name under `drifted/`.
pub(crate) fn drift_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let base = drifted(root).join(relative);
    let mut candidate = base.clone();
    let mut number = 0u32;
    while entry_metadata(&candidate)?.is_some() {
        number += 1;
        let mut name = base.clone().into_os_string();
        name.push(format!(".{number}"));
        candidate = name.into();
    }
    Ok(candidate)
}

/// Saves what is there, swaps the staged files in and commits the staged manifest.
/// On error the journal stays, for [`undo`]. An error means nothing was committed.
pub(crate) fn swap(
    root: &Path,
    provider: &str,
    changes: &[Change],
    mut journal: ApplyJournal,
) -> Result<()> {
    write(root, &Journal::Apply(journal.clone()))?;
    for change in changes.iter().filter(|c| c.existed) {
        let target = root.join(&change.path);
        copy_atomic(&target, &rollback(root).join(&change.path))?;
        if change.new_backup {
            copy_atomic(&target, &backups(root).join(&change.path))?;
        }
        if change.drifted {
            copy_atomic(&target, &drift_path(root, &change.path)?)?;
        }
    }
    fault_point::reached(fault_point::Point::BackedUp)?;
    journal.phase = Phase::Swapping;
    write(root, &Journal::Apply(journal.clone()))?;

    for (index, change) in changes.iter().enumerate() {
        let target = root.join(&change.path);
        match change.action {
            Action::Install => {
                let staged = staged_files(root).join(&change.path);
                if change.existed {
                    keep_mode(&target, &staged)?;
                }
                rename_over(&staged, &target)?;
            }
            Action::Restore => copy_atomic(&backups(root).join(&change.path), &target)?,
            Action::Delete => {
                remove_file_if_exists(&target)?;
                prune_empty(root, &change.path);
            }
        }
        fault_point::reached(fault_point::Point::Swapped(index + 1))?;
    }

    rename_over(
        &staged_manifest(root),
        &vanilla::manifest_path(root, provider),
    )?;
    fault_point::reached(fault_point::Point::Committed)?;
    // The overlay is in place, so a failed cleanup must not fail the apply. The journal
    // stays until the cleanup succeeds, and the next recovery finishes it.
    let _ = finish(root, &journal.retired_backups);
    Ok(())
}

fn finish(root: &Path, retired_backups: &[String]) -> Result<()> {
    for relative in retired_backups {
        remove_backup(root, relative)?;
    }
    fault_point::reached(fault_point::Point::Cleanup)?;
    remove(root)?;
    clear_work(root)
}

/// Undoes an unfinished apply, or finishes the cleanup of a committed one.
pub(crate) fn undo(root: &Path, journal: &ApplyJournal) -> Result<()> {
    let swapping = journal.phase == Phase::Swapping;
    if swapping && entry_metadata(&staged_manifest(root))?.is_none() {
        return finish(root, &journal.retired_backups);
    }
    if swapping {
        for target in &journal.targets {
            let path = root.join(&target.path);
            if target.existed {
                copy_atomic(&rollback(root).join(&target.path), &path)?;
            } else {
                remove_file_if_exists(&path)?;
            }
        }
    }
    for target in journal.targets.iter().filter(|t| t.new_backup) {
        remove_backup(root, &target.path)?;
    }
    // Deepest first; one that still holds something stays.
    let mut dirs = journal.new_dirs.clone();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
    for dir in dirs {
        let _ = fs::remove_dir(root.join(dir));
    }
    remove(root)?;
    clear_work(root)?;
    vanilla::remove_if_empty(root);
    Ok(())
}

/// The replacement keeps the replaced file's mode.
#[cfg(unix)]
fn keep_mode(target: &Path, staged: &Path) -> Result<()> {
    let permissions = fs::metadata(target).map_err(at(target))?.permissions();
    fs::set_permissions(staged, permissions).map_err(at(staged))
}

#[cfg(not(unix))]
fn keep_mode(_target: &Path, _staged: &Path) -> Result<()> {
    Ok(())
}
