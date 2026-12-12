//! Relative-path rules and directory listing.

use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use crate::error::at;
use crate::{FsError, Result};

pub(crate) const VANILLA_DIR: &str = ".lapis-vanilla";
/// Root entries that are Lapis's own and not part of the game.
const EXCLUDED: &[&str] = &[VANILLA_DIR, ".lancommander", "lapis_tree.json"];
const MAX_OVERLAY_PATH: usize = 240;

pub(crate) fn is_excluded_root(name: &str) -> bool {
    EXCLUDED.iter().any(|e| name.eq_ignore_ascii_case(e))
}

/// Normalizes separators to `/` and rejects anything that could leave the root or that
/// Windows would read as something else.
pub fn safe_relative_path(path: &str) -> Result<String> {
    let normalized = path.replace('\\', "/");
    let reject = |reason| {
        Err(FsError::InvalidPath {
            path: path.to_owned(),
            reason,
        })
    };
    if normalized.starts_with('/') {
        return reject("absolute");
    }
    for segment in normalized.split('/') {
        match segment {
            "" => return reject("empty segment"),
            "." | ".." => return reject("'.' or '..' segment"),
            _ if segment.contains(':') => return reject("':' (drive or stream)"),
            _ if segment.chars().any(char::is_control) => return reject("control character"),
            _ if segment.ends_with(['.', ' ']) => return reject("trailing dot or space"),
            _ if is_reserved(segment) => return reject("reserved Windows name"),
            _ => {}
        }
    }
    Ok(normalized)
}

/// [`safe_relative_path`] for a file an overlay is to write: not one of Lapis's own, and no
/// longer than a manifest path may be.
pub fn safe_overlay_path(path: &str) -> Result<String> {
    let normalized = safe_relative_path(path)?;
    let reason = if is_excluded_root(normalized.split('/').next().unwrap_or_default()) {
        "belongs to Lapis"
    } else if normalized.len() > MAX_OVERLAY_PATH {
        "longer than 240 bytes"
    } else {
        return Ok(normalized);
    };
    Err(FsError::InvalidPath {
        path: normalized,
        reason,
    })
}

fn is_reserved(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or_default();
    let stem = stem.trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
}

/// Metadata of the entry itself (links are not followed); `None` when nothing is there.
pub(crate) fn entry_metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(at(path)(e)),
    }
}

/// Removes the folders above `relative` that are now empty, never `base` itself.
pub(crate) fn prune_empty(base: &Path, relative: &str) {
    let mut rest = relative;
    while let Some((parent, _)) = rest.rsplit_once('/') {
        // Fails, and stops the walk, as soon as a folder still holds something.
        if fs::remove_dir(base.join(parent)).is_err() {
            break;
        }
        rest = parent;
    }
}

/// An install root may itself be a link to a folder.
pub(crate) fn require_root(root: &Path) -> Result<()> {
    match fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(FsError::MissingRoot(root.to_path_buf())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Err(FsError::MissingRoot(root.to_path_buf()))
        }
        Err(e) => Err(at(root)(e)),
    }
}

pub(crate) struct Entry {
    pub name: OsString,
    pub path: PathBuf,
    /// Of the entry itself, never a link's target.
    pub metadata: Metadata,
}

pub(crate) fn read_dir(dir: &Path) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(at(dir))? {
        let entry = entry.map_err(at(dir))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(at(&path))?;
        entries.push(Entry {
            name: entry.file_name(),
            path,
            metadata,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// Fails if the path or any folder on the way to it (below `root`) is a link.
pub(crate) fn reject_links(root: &Path, relative: &str) -> Result<()> {
    let mut path = root.to_path_buf();
    for segment in relative.split('/') {
        path.push(segment);
        match entry_metadata(&path) {
            Ok(Some(metadata)) if metadata.file_type().is_symlink() => {
                return Err(FsError::Symlink(path));
            }
            Ok(Some(metadata)) if metadata.is_dir() => {}
            Ok(_) => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Spells `relative` the way the folders on disk do, so a manifest names real files.
pub(crate) fn resolve_case(root: &Path, relative: &str) -> Result<String> {
    let mut dir = root.to_path_buf();
    let mut spelled = Vec::new();
    for segment in relative.split('/') {
        let mut found = segment.to_owned();
        if fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
            let wanted = segment.to_lowercase();
            let names: Vec<String> = read_dir(&dir)?
                .into_iter()
                .filter_map(|e| e.name.into_string().ok())
                .collect();
            if !names.iter().any(|n| n == segment)
                && let Some(name) = names.into_iter().find(|n| n.to_lowercase() == wanted)
            {
                found = name;
            }
        }
        dir.push(&found);
        spelled.push(found);
    }
    Ok(spelled.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_paths_stay_out_of_lapiss_own_and_are_bounded() {
        assert_eq!(safe_overlay_path("a\\b.txt").unwrap(), "a/b.txt");
        assert!(safe_overlay_path(&"a".repeat(240)).is_ok());
        let long = "a".repeat(241);
        for bad in [
            "../a",
            "/a",
            "C:/a",
            "CON",
            ".lapis-vanilla/a",
            ".LanCommander/a",
            "lapis_tree.json",
            &long,
        ] {
            assert!(safe_overlay_path(bad).is_err(), "{bad}");
        }
    }
}
