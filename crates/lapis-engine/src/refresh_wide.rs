//! Which rules take in too much to be trusted, whoever sends them.

use std::borrow::Cow;

use lapis_domain::SavePathRule;

use crate::wide_anchor::anchor_folder;

/// Folders that hold far more than one game's saves, below whatever anchors a save rule.
pub(crate) const TOO_WIDE: &[&str] = &[
    "",
    "appdata",
    "appdata/roaming",
    "appdata/local",
    "appdata/locallow",
    "documents",
    "documents/my games",
    "saved games",
    "desktop",
    "downloads",
    "pictures",
    "videos",
    "music",
    "movies",
    ".config",
    ".local",
    ".local/share",
    ".local/state",
    ".cache",
    "public",
    "public/documents",
    "programdata",
];

/// Whether the rule would take in much more than one game keeps.
pub(crate) fn too_wide(rule: &SavePathRule) -> bool {
    let placed = placed(rule);
    // A short name (`DOCUME~1`) can stand for any folder, a shared one among them.
    if placed.split(['/', '\\']).any(is_short_name) {
        return true;
    }
    let (below, install) = below_anchor(&placed);
    // Windows drops trailing dots and spaces, so `Documents.` is `Documents`.
    let mut segments: Vec<String> = below
        .split(['/', '\\'])
        .map(|s| s.trim_end_matches(['.', ' ']).to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    // OneDrive holds the profile's folders over again.
    let cloud = |s: &String| s == "onedrive" || s.starts_with("onedrive - ");
    if !install && segments.first().is_some_and(cloud) {
        segments.remove(0);
    }
    let below = segments.join("/");
    if install && below.is_empty() {
        return rule.include.is_empty();
    }
    TOO_WIDE.contains(&below.as_str())
}

/// Whether Windows could read `segment` as the 8.3 form of another name.
fn is_short_name(segment: &str) -> bool {
    let segment = segment.trim_end_matches(['.', ' ']);
    let stem = segment.split('.').next().unwrap_or_default();
    let numbered = stem.rsplit_once('~').is_some_and(|(name, number)| {
        !name.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    });
    numbered && stem.chars().count() <= 8
}

/// The rule's path with the folder it starts in, joined as `lapis-saves` resolves them: a
/// path that names no place of its own is below `workingDir`.
fn placed(rule: &SavePathRule) -> Cow<'_, str> {
    let path = rule.path.as_str();
    let first = path.split(['/', '\\']).next().unwrap_or_default();
    let anchored = first.eq_ignore_ascii_case("{InstallDir}")
        || first.starts_with(['~', '$'])
        || (first.starts_with('%') && first.matches('%').count() > 1);
    match rule.working_dir.as_deref() {
        Some(dir) if !anchored && !dir.is_empty() => format!("{dir}/{path}").into(),
        _ => path.into(),
    }
}

/// What follows the anchor of a save path, the anchor itself turned into the folder below
/// the profile it stands for, and whether that is inside the install folder.
fn below_anchor(path: &str) -> (String, bool) {
    const INSTALL: &str = "{InstallDir}";
    let head = path.get(..INSTALL.len());
    if head.is_some_and(|h| h.eq_ignore_ascii_case(INSTALL)) {
        return (path[INSTALL.len()..].to_owned(), true);
    }
    let end = if let Some(end) = path.strip_prefix('%').and_then(|rest| rest.find('%')) {
        end + 2
    } else if path.starts_with(['~', '$']) {
        path.find(['/', '\\']).unwrap_or(path.len())
    } else {
        // A relative path starts in the install folder.
        return (path.to_owned(), true);
    };
    let (anchor, rest) = path.split_at(end);
    (format!("{}{rest}", anchor_folder(anchor)), false)
}

#[cfg(test)]
#[path = "refresh_wide_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "refresh_wide_fixture_tests.rs"]
mod fixture_tests;
