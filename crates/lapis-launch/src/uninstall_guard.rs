//! What may be deleted, and telling whether one path is inside another.

use std::fs;
use std::path::{Component, Path, PathBuf};

use lapis_domain::PrefixTarget;
use lapis_saves::{HostEnv, SavesError, is_shared_folder};
use lapis_store::Store;
use uuid::Uuid;

use crate::{LaunchError, Result};

pub(crate) const UNSAFE_PATH: &str = "uninstall.unsafePath";

pub(crate) fn refuse(code: &'static str, message: impl Into<String>) -> LaunchError {
    LaunchError::Uninstall {
        code,
        message: message.into(),
    }
}

pub(crate) fn unsafe_path(path: &Path, reason: &str) -> LaunchError {
    let message = format!("'{}' can't be deleted: {reason}", path.display());
    refuse(UNSAFE_PATH, message)
}

/// Where an uninstall works.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Disk<'a> {
    pub store: &'a Store,
    pub host: &'a HostEnv,
    pub data_dir: &'a Path,
}

impl Disk<'_> {
    /// Refuses a deletion root outside the data folder that is, as written or where it really
    /// is, shared, part of the data folder or of another game.
    pub(crate) fn check(
        &self,
        game_id: Uuid,
        prefix: Option<&PrefixTarget>,
        path: &Path,
    ) -> Result<()> {
        if !is_plain_absolute(path) {
            return Err(unsafe_path(path, "it is not a full path"));
        }
        let data = Spot::of(self.data_dir);
        for candidate in [path.to_path_buf(), real(path)] {
            if self.is_shared(prefix, &candidate)? {
                return Err(unsafe_path(path, "it is a shared folder"));
            }
            let spot = Spot::of(&candidate);
            if spot.holds(&data) || data.holds(&spot) {
                return Err(unsafe_path(path, "it overlaps the data folder"));
            }
            let text = candidate.to_string_lossy();
            if self.store.overlaps_other_game(game_id, &text)? {
                return Err(unsafe_path(path, "it overlaps another game"));
            }
        }
        Ok(())
    }

    fn is_shared(&self, prefix: Option<&PrefixTarget>, path: &Path) -> Result<bool> {
        let shared = match is_shared_folder(self.host, prefix, path) {
            // A prefix that isn't there shares nothing.
            Err(SavesError::PrefixNotFound(_)) => is_shared_folder(self.host, None, path),
            other => other,
        };
        Ok(shared?)
    }
}

/// Absolute and without `..`.
pub(crate) fn is_plain_absolute(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)
}

/// Where `path` really is: links are resolved in its longest existing ancestor, and the rest
/// is kept as written.
fn real(path: &Path) -> PathBuf {
    let resolved = path.ancestors().find_map(|ancestor| {
        let base = fs::canonicalize(ancestor).ok()?;
        Some(base.join(path.strip_prefix(ancestor).ok()?))
    });
    resolved.unwrap_or_else(|| path.to_path_buf())
}

fn parts(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let text = c.as_os_str().to_string_lossy();
            if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{share}")
            } else if let Some(drive) = text.strip_prefix(r"\\?\") {
                drive.to_owned()
            } else {
                text.into_owned()
            }
        })
        .collect()
}

fn folded(parts: &[String]) -> Vec<String> {
    parts.iter().map(|p| p.to_lowercase()).collect()
}

/// A path as written and where it really is. Refusals and equality ignore case, so that a
/// doubt errs towards "inside"; what a deletion takes with it is told by the exact names.
#[derive(Debug, Clone)]
pub(crate) struct Spot {
    written: Vec<String>,
    real: Vec<String>,
    exact_written: Vec<String>,
    exact_real: Vec<String>,
}

impl PartialEq for Spot {
    fn eq(&self, other: &Self) -> bool {
        self.written == other.written && self.real == other.real
    }
}

impl Spot {
    pub(crate) fn of(path: &Path) -> Self {
        let (exact_written, exact_real) = (parts(path), parts(&real(path)));
        Self {
            written: folded(&exact_written),
            real: folded(&exact_real),
            exact_written,
            exact_real,
        }
    }

    /// Whether `other` is this or inside it, as written or really. For refusals.
    pub(crate) fn holds(&self, other: &Self) -> bool {
        other.written.starts_with(&self.written) || other.real.starts_with(&self.real)
    }

    /// Whether deleting the tree here deletes `other`. A doubt says no: what is then listed
    /// again is found gone.
    pub(crate) fn really_holds(&self, other: &Self) -> bool {
        other.exact_real.starts_with(&self.exact_real)
    }

    /// Whether `other` is written as a path below this one.
    pub(crate) fn names(&self, other: &Self) -> bool {
        other.exact_written.starts_with(&self.exact_written)
    }
}

#[cfg(test)]
#[path = "uninstall_guard_tests.rs"]
mod tests;
