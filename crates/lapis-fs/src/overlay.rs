//! Layering an overlay over a base install. Everything is checked before the folder is
//! touched; the swap itself is journaled (`journal.rs`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::{OverlayFileRecord, OverlayManifest, OverlaySafety, ProtectionInfo};

use crate::atomic::{copy_atomic, write_atomic};
use crate::hash::current_hash;
use crate::journal::{self, Action, ApplyJournal, Change, Phase, Target};
use crate::paths::{
    entry_metadata, is_excluded_root, reject_links, require_root, resolve_case, safe_relative_path,
};
use crate::vanilla::{self, backups, load_manifests, valid_provider};
use crate::{FsError, Result, hash_file, inspect_protection, recover_overlay};

#[derive(Debug, Clone)]
pub enum OverlaySource {
    Bytes(Vec<u8>),
    File(PathBuf),
}

#[derive(Debug, Clone)]
pub struct OverlayFile {
    /// Relative to the install root.
    pub path: String,
    pub source: OverlaySource,
}

#[derive(Debug, Clone)]
pub struct OverlayRequest {
    pub provider: String,
    pub version: Option<String>,
    /// The whole overlay: files of an earlier version that are not listed are removed.
    pub files: Vec<OverlayFile>,
    /// What the store says about the game. The install is inspected as well.
    pub protection: ProtectionInfo,
    /// The player agreed to overlay a title with non-invasive protection.
    pub confirmed: bool,
    pub applied_at: DateTime<Utc>,
}

/// Applies (or reapplies) one provider's overlay. A failure leaves the folder as it was.
/// Once committed it succeeds: a cleanup that fails is left to [`recover_overlay`].
pub fn apply_overlay(root: &Path, request: &OverlayRequest) -> Result<OverlayManifest> {
    require_root(root)?;
    recover_overlay(root)?;
    guard(root, request)?;
    let plan = plan(root, request)?;
    let result = execute(root, request, plan);
    #[cfg(test)]
    if matches!(result, Err(FsError::Injected { crash: true })) {
        return result;
    }
    if result.is_err() {
        recover_overlay(root)?;
    }
    result
}

fn guard(root: &Path, request: &OverlayRequest) -> Result<()> {
    let protection = request.protection.merge(&inspect_protection(root)?);
    match OverlaySafety::for_protection(&protection, OverlaySafety::Automatic) {
        OverlaySafety::Blocked => Err(FsError::ProtectedTitle {
            reasons: protection.blocking_reasons(),
        }),
        OverlaySafety::AskFirst if !request.confirmed => Err(FsError::NeedsConfirmation),
        _ => Ok(()),
    }
}

struct Planned<'a> {
    change: Change,
    /// For installs: the content and the original it replaces.
    install: Option<(&'a OverlaySource, Option<(u64, String)>)>,
}

struct Plan<'a> {
    previous: Option<OverlayManifest>,
    files: Vec<Planned<'a>>,
}

fn plan<'a>(root: &Path, request: &'a OverlayRequest) -> Result<Plan<'a>> {
    let provider = &request.provider;
    if !valid_provider(provider) {
        return Err(FsError::InvalidProvider(provider.clone()));
    }
    let (own, others): (Vec<_>, Vec<_>) = load_manifests(root)?
        .into_iter()
        .partition(|m| m.provider == *provider);
    let previous = own.into_iter().next();
    let records: HashMap<String, &OverlayFileRecord> = previous
        .iter()
        .flat_map(|m| &m.files)
        .map(|r| (r.path.to_lowercase(), r))
        .collect();

    let paths = target_paths(root, request, &records)?;
    let mut files = Vec::new();
    for (path, file) in paths.iter().zip(&request.files) {
        let lower = path.to_lowercase();
        if let Some(owner) = others
            .iter()
            .find(|m| m.files.iter().any(|r| r.path.to_lowercase() == lower))
        {
            return Err(FsError::PathOwned {
                path: path.clone(),
                provider: owner.provider.clone(),
            });
        }
        let current = current_hash(root, path)?;
        let record = records.get(&lower);
        let (original, new_backup) = match record {
            Some(record) => (kept_original(root, record)?, false),
            None => first_original(root, path, current.as_ref())?,
        };
        files.push(Planned {
            change: Change {
                path: path.clone(),
                action: Action::Install,
                existed: current.is_some(),
                new_backup,
                drifted: drifted(record.copied(), current.as_ref()),
            },
            install: Some((&file.source, original)),
        });
    }

    let kept: HashSet<String> = paths.iter().map(|p| p.to_lowercase()).collect();
    for record in previous.iter().flat_map(|m| &m.files) {
        if kept.contains(&record.path.to_lowercase()) {
            continue;
        }
        reject_links(root, &record.path)?;
        let current = current_hash(root, &record.path)?;
        let action = match kept_original(root, record)? {
            Some(_) => Action::Restore,
            None => Action::Delete,
        };
        files.push(Planned {
            change: Change {
                path: record.path.clone(),
                action,
                existed: current.is_some(),
                new_backup: false,
                drifted: drifted(Some(record), current.as_ref()),
            },
            install: None,
        });
    }
    Ok(Plan { previous, files })
}

/// The request's paths, validated and spelled like what is on disk.
fn target_paths(
    root: &Path,
    request: &OverlayRequest,
    records: &HashMap<String, &OverlayFileRecord>,
) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    for file in &request.files {
        let path = safe_relative_path(&file.path)?;
        if is_excluded_root(path.split('/').next().unwrap_or_default()) {
            return Err(FsError::InvalidPath {
                path,
                reason: "belongs to Lapis",
            });
        }
        let mut spelled = resolve_case(root, &path)?;
        if let Some(record) = records.get(&spelled.to_lowercase()) {
            spelled.clone_from(&record.path);
        }
        // After spelling: on Linux a differently cased link would otherwise slip through.
        reject_links(root, &spelled)?;
        paths.push(spelled);
    }

    let mut seen = HashSet::new();
    for path in &paths {
        if !seen.insert(path.to_lowercase()) {
            return Err(FsError::DuplicatePath(path.clone()));
        }
    }
    // A folder can't also be a file, and must be spelled one way.
    let mut folders: HashMap<String, &str> = HashMap::new();
    for path in &paths {
        for (end, _) in path.match_indices('/') {
            let folder = &path[..end];
            let lower = folder.to_lowercase();
            if seen.contains(&lower) || *folders.entry(lower).or_insert(folder) != folder {
                return Err(FsError::DuplicatePath(folder.to_owned()));
            }
            if entry_metadata(&root.join(folder))?.is_some_and(|m| !m.is_dir()) {
                return Err(FsError::TargetBlocked(root.join(folder)));
            }
        }
    }
    Ok(paths)
}

fn drifted(record: Option<&OverlayFileRecord>, current: Option<&(u64, String)>) -> bool {
    record
        .zip(current)
        .is_some_and(|(record, (_, hash))| record.blake3 != *hash)
}

/// The first original of an already owned path, checked against its backup.
fn kept_original(root: &Path, record: &OverlayFileRecord) -> Result<Option<(u64, String)>> {
    let (true, Some(size), Some(hash)) = (
        record.replaced,
        record.original_size,
        &record.original_blake3,
    ) else {
        return Ok(None);
    };
    match current_hash(&backups(root), &record.path)? {
        Some((_, found)) if found == *hash => Ok(Some((size, hash.clone()))),
        _ => Err(FsError::BackupInvalid(record.path.clone())),
    }
}

/// The original of a newly claimed path, and whether it still has to be backed up.
/// A backup already there is never overwritten.
fn first_original(
    root: &Path,
    path: &str,
    current: Option<&(u64, String)>,
) -> Result<(Option<(u64, String)>, bool)> {
    let backup = current_hash(&backups(root), path)?;
    if backup.is_some() && backup.as_ref() != current {
        return Err(FsError::OrphanBackup(backups(root).join(path)));
    }
    Ok((current.cloned(), current.is_some() && backup.is_none()))
}

fn execute(root: &Path, request: &OverlayRequest, plan: Plan<'_>) -> Result<OverlayManifest> {
    vanilla::ensure_dir(root)?;
    let mut records = Vec::new();
    for planned in &plan.files {
        let Some((source, original)) = &planned.install else {
            continue;
        };
        let staged = journal::staged_files(root).join(&planned.change.path);
        match source {
            OverlaySource::Bytes(bytes) => write_atomic(&staged, bytes)?,
            OverlaySource::File(from) => copy_atomic(from, &staged)?,
        }
        let (size, blake3) = hash_file(&staged)?;
        records.push(OverlayFileRecord {
            path: planned.change.path.clone(),
            replaced: original.is_some(),
            size,
            blake3,
            original_size: original.as_ref().map(|(size, _)| *size),
            original_blake3: original.as_ref().map(|(_, hash)| hash.clone()),
        });
    }
    let manifest = OverlayManifest {
        schema: OverlayManifest::SCHEMA,
        provider: request.provider.clone(),
        version: request.version.clone(),
        applied_at: request.applied_at,
        files: records,
    };
    let staged = journal::staged_manifest(root);
    write_atomic(&staged, &vanilla::manifest_json(&staged, &manifest)?)?;

    let changes: Vec<Change> = plan.files.iter().map(|p| p.change.clone()).collect();
    let journal = ApplyJournal {
        phase: Phase::BackingUp,
        targets: changes
            .iter()
            .map(|c| Target {
                path: c.path.clone(),
                existed: c.existed,
                new_backup: c.new_backup,
            })
            .collect(),
        new_dirs: journal::missing_folders(root, &changes)?,
        retired_backups: changes
            .iter()
            .filter(|c| c.action == Action::Restore)
            .map(|c| c.path.clone())
            .collect(),
        previous: plan.previous,
    };
    journal::swap(root, &request.provider, &changes, journal)?;
    Ok(manifest)
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
