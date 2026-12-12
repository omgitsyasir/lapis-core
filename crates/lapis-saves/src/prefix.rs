//! Windows folders inside a Wine or Proton prefix, on a case-sensitive filesystem.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::PrefixTarget;

use crate::{Result, SavesError};

/// `drive_c` of a Wine prefix, or of a Proton `compatdata` folder.
pub(crate) fn drive_c(target: &PrefixTarget) -> Result<PathBuf> {
    [
        target.prefix.join("drive_c"),
        target.prefix.join("pfx").join("drive_c"),
    ]
    .into_iter()
    .find(|path| path.is_dir())
    .ok_or_else(|| SavesError::PrefixNotFound(target.prefix.clone()))
}

/// Appends `segments` to `base`, taking the spelling of whatever already exists. An exact
/// match wins over one that differs in case.
pub(crate) fn match_case<'a>(base: &Path, segments: impl IntoIterator<Item = &'a str>) -> PathBuf {
    let mut path = base.to_path_buf();
    for segment in segments {
        let wanted = segment.to_lowercase();
        let mut names: Vec<String> = fs::read_dir(&path)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.to_lowercase() == wanted)
            .collect();
        names.sort_by_key(|name| (name != segment, name.clone()));
        path.push(names.first().map_or(segment, String::as_str));
    }
    path
}

/// Where a Windows known folder is: in the user's profile or not, and the folders below.
pub(crate) fn known_folder(name: &str) -> Option<(bool, &'static [&'static str])> {
    Some(match name {
        "USERPROFILE" => (true, &[]),
        "APPDATA" => (true, &["AppData", "Roaming"]),
        "LOCALAPPDATA" => (true, &["AppData", "Local"]),
        "LOCALLOW" => (true, &["AppData", "LocalLow"]),
        "DOCUMENTS" => (true, &["Documents"]),
        "SAVEDGAMES" => (true, &["Saved Games"]),
        "PROGRAMDATA" => (false, &["ProgramData"]),
        "PUBLIC" => (false, &["users", "Public"]),
        _ => return None,
    })
}
