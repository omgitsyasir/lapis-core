//! The folder below the user profile that a save rule's anchor variable stands for, so that
//! `%DOCUMENTS%/My Games` is judged as `Documents/My Games`.

/// Windows anchors (compared without case) and what they stand for below the profile.
pub(crate) const WINDOWS: &[(&str, &str)] = &[
    ("USERPROFILE", ""),
    ("APPDATA", "appdata/roaming"),
    ("LOCALAPPDATA", "appdata/local"),
    ("LOCALLOW", "appdata/locallow"),
    ("DOCUMENTS", "documents"),
    ("SAVEDGAMES", "saved games"),
    ("PUBLIC", "public"),
    ("PROGRAMDATA", "programdata"),
];

/// XDG base folders and what they stand for below the home folder.
pub(crate) const XDG: &[(&str, &str)] = &[
    ("XDG_DATA_HOME", ".local/share"),
    ("XDG_CONFIG_HOME", ".config"),
    ("XDG_STATE_HOME", ".local/state"),
    ("XDG_CACHE_HOME", ".cache"),
];

/// What `anchor` (`%NAME%`, `~`, `$NAME` or `${NAME}`) stands for below the profile; `""`
/// for the profile itself and for any anchor not known here, which alone is too wide.
pub(crate) fn anchor_folder(anchor: &str) -> &'static str {
    if let Some(name) = anchor.strip_prefix('%').and_then(|a| a.strip_suffix('%')) {
        let found = WINDOWS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        return found.map_or("", |(_, folder)| folder);
    }
    let name = anchor.strip_prefix('$').unwrap_or_default();
    let name = name
        .strip_prefix('{')
        .and_then(|n| n.strip_suffix('}'))
        .unwrap_or(name);
    XDG.iter()
        .find(|(n, _)| *n == name)
        .map_or("", |(_, folder)| folder)
}
