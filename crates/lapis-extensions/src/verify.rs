//! Whether a package is intact: exactly the files its manifest lists, with the listed sizes
//! and hashes. Only reads files; nothing is ever executed.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::ExtensionManifest;

use crate::ExtensionError;
use crate::load::MANIFEST_NAME;

/// Why a package can't be used, sorted by what went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Problem {
    /// A file is missing, changed, of the wrong size, unlisted, or a link.
    Integrity(String),
    /// Not made for this platform, which is named.
    WrongPlatform(String),
    /// Over a file count or size limit.
    TooLarge(String),
    Other(String),
}

impl Problem {
    /// For people.
    pub fn reason(&self) -> String {
        match self {
            Self::WrongPlatform(platform) => format!("not made for {platform}"),
            Self::Integrity(reason) | Self::TooLarge(reason) | Self::Other(reason) => {
                reason.clone()
            }
        }
    }

    pub fn into_error(self, id: &str) -> ExtensionError {
        let id = id.to_owned();
        match self {
            Self::Integrity(reason) => ExtensionError::Integrity { id, reason },
            Self::WrongPlatform(platform) => ExtensionError::WrongPlatform { id, platform },
            Self::TooLarge(reason) => ExtensionError::TooLarge(reason),
            Self::Other(reason) => ExtensionError::NotUsable { id, reason },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verification {
    Sound,
    Refused(Problem),
}

impl Verification {
    /// Why the package can't be used, if it can't.
    pub fn problem(&self) -> Option<&Problem> {
        match self {
            Self::Sound => None,
            Self::Refused(problem) => Some(problem),
        }
    }
}

pub(crate) fn verify(folder: &Path, manifest: &ExtensionManifest) -> Verification {
    match check_files(folder, manifest) {
        Ok(()) => Verification::Sound,
        Err(reason) => Verification::Refused(Problem::Integrity(reason)),
    }
}

/// The folder holds exactly the listed files, with the listed sizes and hashes.
pub(crate) fn check_files(folder: &Path, manifest: &ExtensionManifest) -> Result<(), String> {
    let mut unlisted = list_files(folder)?;
    unlisted.remove(MANIFEST_NAME);

    for file in &manifest.files {
        let Some(path) = unlisted.remove(&file.path) else {
            return Err(format!("'{}' is missing", file.path));
        };
        let (size, hash) = lapis_fs::hash_file(&path).map_err(|e| e.to_string())?;
        if size != file.size {
            return Err(format!("'{}' has the wrong size", file.path));
        }
        if !hash.eq_ignore_ascii_case(&file.blake3) {
            return Err(format!("'{}' has been changed", file.path));
        }
    }

    match unlisted.keys().min() {
        Some(extra) => Err(format!("'{extra}' is not listed in the manifest")),
        None => Ok(()),
    }
}

/// Every file below `folder`, by its `/`-separated relative path.
fn list_files(folder: &Path) -> Result<HashMap<String, PathBuf>, String> {
    let mut files = HashMap::new();
    let mut pending = vec![(folder.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = pending.pop() {
        let unreadable = |e| format!("can't read {}: {e}", dir.display());
        for entry in fs::read_dir(&dir).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            let Ok(name) = entry.file_name().into_string() else {
                return Err("a file name is not UTF-8".into());
            };
            let relative = format!("{prefix}{name}");
            let kind = entry.file_type().map_err(unreadable)?;
            if kind.is_dir() {
                pending.push((entry.path(), format!("{relative}/")));
            } else if kind.is_file() {
                files.insert(relative, entry.path());
            } else {
                return Err(format!("'{relative}' is a link or special file"));
            }
        }
    }
    Ok(files)
}
