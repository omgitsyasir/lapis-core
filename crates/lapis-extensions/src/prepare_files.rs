//! Checking what an overlay pack's `prepare` staged before any of it reaches the game.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{ExtensionError, Result};

/// The most a `prepare` may stage in all: 1 GiB. There is no cap per file.
pub const MAX_PREPARED_BYTES: u64 = 1 << 30;

/// A staged file that passed every check, ready to be laid over the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedFile {
    /// Relative to the install folder (and to the staging folder), `/`-separated.
    pub path: String,
    /// Where it is in the staging folder.
    pub source: PathBuf,
    pub size: u64,
    /// BLAKE3 hex of its bytes when checked; the overlay must write exactly these.
    pub blake3: String,
}

/// Checks the `files` a `prepare` returned against `staging`: each is a safe overlay path
/// under one of `target_dirs` (`""` is every path; compared ignoring ASCII case), names a
/// regular file inside `staging` reached through no link, and is listed once ignoring case.
/// Any of those failing is [`ExtensionError::PrepareFailed`]. Then their sizes are added up,
/// before anything is read or copied: over `limit` is [`ExtensionError::PrepareTooLarge`].
pub fn collect_prepared(
    staging: &Path,
    target_dirs: &[String],
    files: &[String],
    limit: u64,
) -> Result<Vec<PreparedFile>> {
    let refuse = |path: &str, reason: &str| {
        Err(ExtensionError::PrepareFailed(format!(
            "returned file '{path}' {reason}"
        )))
    };
    let root = fs::canonicalize(staging)
        .map_err(|e| ExtensionError::PrepareFailed(format!("the staging folder: {e}")))?;
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut total = 0u64;
    for named in files {
        let Ok(path) = lapis_fs::safe_overlay_path(named) else {
            return refuse(named, "is not a safe relative path");
        };
        if !target_dirs.iter().any(|dir| is_under(&path, dir)) {
            return refuse(&path, "is not under a target folder");
        }
        if !seen.insert(path.to_lowercase()) {
            return refuse(&path, "is listed twice");
        }
        let source = staging.join(&path);
        let Some(size) = staged_size(&root, staging, &path) else {
            return refuse(&path, "is not a regular file inside the staging folder");
        };
        total = total.saturating_add(size);
        found.push((path, source));
    }
    if total > limit {
        return Err(ExtensionError::PrepareTooLarge {
            bytes: total,
            limit,
        });
    }
    found
        .into_iter()
        .map(|(path, source)| {
            let (size, blake3) = lapis_fs::hash_file(&source)?;
            Ok(PreparedFile {
                path,
                source,
                size,
                blake3,
            })
        })
        .collect()
}

/// Whether `path` lies below `dir`, ignoring ASCII case.
fn is_under(path: &str, dir: &str) -> bool {
    if dir.is_empty() {
        return true;
    }
    path.len() > dir.len() + 1
        && path.as_bytes().get(dir.len()) == Some(&b'/')
        && path
            .get(..dir.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(dir))
}

/// The size of the regular file at `path` in `staging`, when every folder on the way is a
/// real folder, not a link, and the file really is inside `root` (the canonical staging).
fn staged_size(root: &Path, staging: &Path, path: &str) -> Option<u64> {
    let mut at = staging.to_path_buf();
    let segments: Vec<&str> = path.split('/').collect();
    let (name, folders) = segments.split_last()?;
    for folder in folders {
        at.push(folder);
        let meta = fs::symlink_metadata(&at).ok()?;
        if !meta.file_type().is_dir() {
            return None;
        }
    }
    at.push(name);
    let meta = fs::symlink_metadata(&at).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    fs::canonicalize(&at)
        .ok()
        .filter(|real| real.starts_with(root))
        .map(|_| meta.len())
}

#[cfg(test)]
#[path = "prepare_files_tests.rs"]
mod tests;
