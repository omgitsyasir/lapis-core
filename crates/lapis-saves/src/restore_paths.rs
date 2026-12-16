//! Where the files of a restored snapshot go.

use std::fs;
use std::path::{Path, PathBuf};

use crate::prefix::match_case;
use crate::{Result, SaveLocation, SavesError};

pub(crate) fn fold(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Where a snapshot file goes. Links inside the location are refused; the folders leading
/// to it may be links, as a Wine prefix's `Documents` often is.
pub(crate) fn target(location: &SaveLocation, relative: &str) -> Result<PathBuf> {
    let segments: Vec<&str> = relative.split('/').filter(|s| !s.is_empty()).collect();
    let path = if location.ignore_case {
        match_case(&location.path, segments.iter().copied())
    } else {
        segments
            .iter()
            .fold(location.path.clone(), |p, s| p.join(s))
    };
    let inside = path
        .ancestors()
        .take_while(|p| p.starts_with(&location.path));
    for part in inside {
        if fs::symlink_metadata(part).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(SavesError::SymlinkInPath(part.to_path_buf()));
        }
    }
    if path.is_dir() {
        return Err(SavesError::TargetIsDirectory(path));
    }
    Ok(path)
}
