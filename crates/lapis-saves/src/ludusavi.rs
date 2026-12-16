//! Translates Ludusavi manifest path templates into the portable [`SavePathRule`] form that
//! `resolve_rules` expands. Pure: no IO. Registry entries are not translated here.

use lapis_domain::{Os, SavePathRule};

use crate::SkipReason;

/// Placeholders that become a portable prefix whatever the OS.
const PLACEHOLDERS: &[(&str, &str)] = &[
    ("base", "{InstallDir}"),
    ("winAppData", "%APPDATA%"),
    ("winLocalAppData", "%LOCALAPPDATA%"),
    ("winLocalAppDataLow", "%LOCALLOW%"),
    ("winDocuments", "%DOCUMENTS%"),
    ("winPublic", "%PUBLIC%"),
    ("winProgramData", "%PROGRAMDATA%"),
    ("xdgData", "$XDG_DATA_HOME"),
    ("xdgConfig", "$XDG_CONFIG_HOME"),
    ("storeUserId", "{StoreUserId}"),
];

/// Translates one Ludusavi `files` key. `os` comes from the entry's `when.os` (`None` = every
/// OS); `install_dirs` are the game's `installDir` names, the first standing for `<game>`.
pub fn ludusavi_rule(
    template: &str,
    os: Option<Os>,
    install_dirs: &[String],
) -> Result<SavePathRule, SkipReason> {
    let text = template.trim().replace('\\', "/");
    if text.contains("**") {
        return Err(SkipReason::Wildcard);
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if c != '<' {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest.find('>').ok_or(SkipReason::UnknownVariable)?;
        let name = &rest[1..end];
        rest = &rest[end + 1..];
        match name {
            "root" => {
                rest = rest
                    .strip_prefix("/<game>")
                    .ok_or(SkipReason::UnknownVariable)?;
                out.push_str("{InstallDir}");
            }
            "home" if os == Some(Os::Windows) => out.push_str("%USERPROFILE%"),
            "home" => out.push('~'),
            "game" => {
                let dir = install_dirs.first().filter(|d| !d.trim().is_empty());
                out.push_str(dir.ok_or(SkipReason::UnknownVariable)?.trim());
            }
            _ => {
                let (_, portable) = PLACEHOLDERS
                    .iter()
                    .find(|(n, _)| *n == name)
                    .ok_or(SkipReason::UnknownVariable)?;
                out.push_str(portable);
            }
        }
    }
    let path = out.trim_end_matches('/');
    if path.is_empty() {
        return Err(SkipReason::UnknownVariable);
    }
    let segments: Vec<&str> = path.split('/').collect();
    let wild = |s: &&str| s.contains(['*', '?']);
    let last = segments.len() - 1;
    let rule = match segments.iter().position(wild) {
        None => SavePathRule::file(path, Vec::new()),
        Some(index) if index == last && index > 0 => SavePathRule {
            path: segments[..last].join("/"),
            include: vec![segments[last].to_owned()],
            ..Default::default()
        },
        Some(_) => return Err(SkipReason::Wildcard),
    };
    Ok(SavePathRule {
        os: os.into_iter().collect(),
        ..rule
    })
}

/// The `Os` of a Ludusavi `when.os` value (`windows`, `linux`, `mac`).
pub fn ludusavi_os(name: &str) -> Option<Os> {
    match name {
        "windows" => Some(Os::Windows),
        "linux" => Some(Os::Linux),
        "mac" => Some(Os::Macos),
        _ => None,
    }
}

#[cfg(test)]
#[path = "ludusavi_tests.rs"]
mod tests;
