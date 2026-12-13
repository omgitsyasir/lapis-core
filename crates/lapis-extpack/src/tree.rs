//! Walking a staging tree into the file list of a manifest. Links are never followed.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{PackError, Result};

const MANIFEST_NAME: &str = lapis_extensions::MANIFEST_NAME;
/// The limits `install_extension` enforces on a package.
const MAX_FILES: usize = 5000;
const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// A regular file of the staging tree.
#[derive(Debug, Clone)]
pub struct StagedFile {
    /// Relative, `/`-separated.
    pub path: String,
    pub absolute: PathBuf,
    pub size: u64,
    /// Lowercase BLAKE3 hex.
    pub blake3: String,
    /// Any execute bit is set (always false off Unix).
    pub executable: bool,
}

fn refuse(reason: String) -> PackError {
    PackError::Tree(reason)
}

/// Every file below `root`, sorted by path bytes.
pub fn walk(root: &Path) -> Result<Vec<StagedFile>> {
    let top = fs::canonicalize(root).map_err(PackError::io(root))?;
    if !top.is_dir() {
        return Err(refuse(format!("{} is not a folder", root.display())));
    }
    let mut files = Vec::new();
    let mut pending = vec![(top.clone(), String::new())];
    let mut total = 0u64;

    while let Some((dir, prefix)) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(PackError::io(&dir))? {
            let entry = entry.map_err(PackError::io(&dir))?;
            let Ok(name) = entry.file_name().into_string() else {
                return Err(refuse(format!(
                    "a file name in {} is not UTF-8",
                    dir.display()
                )));
            };
            let relative = format!("{prefix}{name}");
            check_name(&relative)?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(PackError::io(&path))?;
            let kind = meta.file_type();
            if kind.is_symlink() {
                return Err(refuse(format!("'{relative}' is a link")));
            }
            if !kind.is_dir() && !kind.is_file() {
                return Err(refuse(format!("'{relative}' is a special file")));
            }
            let real = fs::canonicalize(&path).map_err(PackError::io(&path))?;
            if !real.starts_with(&top) {
                return Err(refuse(format!("'{relative}' is outside the staging tree")));
            }
            if kind.is_dir() {
                pending.push((path, format!("{relative}/")));
                continue;
            }
            if relative.eq_ignore_ascii_case(MANIFEST_NAME) {
                return Err(refuse(format!(
                    "the staging tree holds a root-level {MANIFEST_NAME}; it is generated"
                )));
            }
            total = total.saturating_add(meta.len());
            if files.len() >= MAX_FILES || total > MAX_TOTAL_BYTES {
                return Err(refuse("more than 5000 files or 2 GiB".into()));
            }
            let (size, blake3) = lapis_fs::hash_file(&path).map_err(|e| refuse(e.to_string()))?;
            files.push(StagedFile {
                path: relative,
                absolute: path,
                size,
                blake3,
                executable: has_execute_bit(&meta),
            });
        }
    }
    if files.is_empty() {
        return Err(refuse(format!("{} holds no files", root.display())));
    }
    files.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    Ok(files)
}

/// The rules of a manifest path; `validate` checks them again on the finished manifest.
fn check_name(relative: &str) -> Result<()> {
    let shown = relative.escape_default();
    if relative.contains(['\\', ':']) {
        return Err(refuse(format!("'{shown}' holds a backslash or colon")));
    }
    if relative.len() > 240 || relative.chars().any(char::is_control) {
        return Err(refuse(format!(
            "'{shown}' is too long or has control characters"
        )));
    }
    let part = relative.rsplit('/').next().unwrap_or(relative);
    if part.ends_with('.') || part.ends_with(' ') || part.trim().is_empty() {
        return Err(refuse(format!("'{shown}' ends with a dot or space")));
    }
    Ok(())
}

#[cfg(unix)]
fn has_execute_bit(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn has_execute_bit(_meta: &fs::Metadata) -> bool {
    false
}
