//! Where a transfer may write: the destination and its staging folders, which share a volume
//! so that renames between them are atomic.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use lapis_domain::TransferJob;
use uuid::Uuid;

use crate::error::at;
use crate::{ManagerError, Result};

const STAGING: &str = ".lapis-staging";

/// The rules that hold whatever is on disk.
pub(crate) fn validate(destination: &Path) -> Result<()> {
    let reject = |reason| Err(invalid(destination, reason));
    if !destination.is_absolute() {
        return reject("not an absolute path");
    }
    if destination.file_name().is_none() || destination.parent().is_none() {
        return reject("not a folder inside another");
    }
    if destination.to_str().is_none() {
        return reject("not UTF-8");
    }
    for component in destination.components() {
        match component {
            Component::ParentDir => return reject("contains '..'"),
            Component::Normal(name) if name.eq_ignore_ascii_case(STAGING) => {
                return reject("inside a staging folder");
            }
            _ => {}
        }
    }
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.file_type().is_symlink() => reject("is a link"),
        Ok(metadata) if !metadata.is_dir() => reject("is not a folder"),
        _ => Ok(()),
    }
}

/// A folder with something in it is only replaced when it is the game's own install.
pub(crate) fn check_replaceable(destination: &Path, install_dir: Option<&Path>) -> Result<()> {
    validate(destination)?;
    if is_non_empty(destination)? && !install_dir.is_some_and(|d| same_dir(d, destination)) {
        return Err(invalid(
            destination,
            "not empty, and not this game's install",
        ));
    }
    Ok(())
}

/// `false` for a folder that is missing.
pub(crate) fn is_non_empty(path: &Path) -> Result<bool> {
    match fs::read_dir(path) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(at(path)(e)),
    }
}

/// Whether two paths name the same folder, as the platform spells names.
pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    let key = |path: &Path| -> Vec<String> {
        path.components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| {
                let name = c.as_os_str().to_string_lossy();
                if cfg!(windows) {
                    name.to_lowercase()
                } else {
                    name.into_owned()
                }
            })
            .collect()
    };
    key(a) == key(b)
}

fn staging_root(destination: &Path) -> PathBuf {
    destination
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(STAGING)
}

/// Where the provider writes.
pub(crate) fn staging_dir(destination: &Path, job: Uuid) -> PathBuf {
    staging_root(destination).join(job.to_string())
}

/// Where the replaced install waits until the new one is recorded.
pub(crate) fn retired_dir(destination: &Path, job: Uuid) -> PathBuf {
    staging_root(destination).join(format!("{job}.old"))
}

/// The folders a job may have on disk besides its destination: its staging folder and the
/// one a replaced install waits in. Empty for a job without a destination. Nothing is
/// checked to exist.
#[must_use]
pub fn job_folders(job: &TransferJob) -> Vec<PathBuf> {
    match job.destination.as_deref() {
        Some(destination) if !destination.is_empty() => {
            let destination = Path::new(destination);
            vec![
                staging_dir(destination, job.id),
                retired_dir(destination, job.id),
            ]
        }
        _ => Vec::new(),
    }
}

/// Creates the job's staging folder, never through a link.
pub(crate) fn ensure_staging(destination: &Path, job: Uuid) -> Result<PathBuf> {
    let staging = staging_dir(destination, job);
    for folder in [staging_root(destination), staging.clone()] {
        if fs::symlink_metadata(&folder).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(invalid(&folder, "is a link"));
        }
    }
    fs::create_dir_all(&staging).map_err(at(&staging))?;
    Ok(staging)
}

fn invalid(path: &Path, reason: &'static str) -> ManagerError {
    ManagerError::InvalidDestination {
        path: path.to_path_buf(),
        reason,
    }
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
