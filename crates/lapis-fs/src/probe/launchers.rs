//! Third-party launchers and storefront runtimes a game folder points at (advisory).

use crate::markers::normalize;

/// Whole-name markers (normalized: lowercase alphanumerics; files also match without extension).
const NAMES: &[(&str, &[&str])] = &[
    (
        "Ubisoft Connect",
        &[
            "uplayr1loader",
            "uplayr1loader64",
            "uplayr2loader",
            "uplayr2loader64",
            "upcr1loader64",
            "upcr2loader64",
        ],
    ),
    ("Rockstar Games Launcher", &["playgtav"]),
    (
        "Epic Online Services",
        &["eossdkwin64shipping", "eossdkwin32shipping"],
    ),
    ("Battle.net", &["battlenetlauncher"]),
];

/// Path markers: the lowercase `/`-joined relative path equals or ends with one of these.
const PATHS: &[(&str, &[&str])] = &[
    (
        "EA app",
        &[
            "core/activation.dll",
            "core/activation64.dll",
            "__installer/installerdata.xml",
        ],
    ),
    ("Battle.net", &[".build.info", ".product.db"]),
];

/// The launcher labels `rel_path` (relative, `/`-separated) points at.
pub(crate) fn detect(rel_path: &str, is_file: bool) -> Vec<&'static str> {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let full = normalize(name);
    let stem_name = name.rsplit_once('.').filter(|_| is_file).map(|(s, _)| s);
    let stem = stem_name.map(normalize);
    let lower = rel_path.to_ascii_lowercase();
    let mut found = Vec::new();
    for (label, names) in NAMES {
        if names
            .iter()
            .any(|n| *n == full || stem.as_deref() == Some(*n))
        {
            found.push(*label);
        }
    }
    for (label, paths) in PATHS {
        let hit = paths
            .iter()
            .any(|p| lower == *p || lower.ends_with(&format!("/{p}")));
        if hit {
            found.push(*label);
        }
    }
    if is_file {
        let norm_stem = stem.as_deref().unwrap_or_default();
        if norm_stem.starts_with("eaanticheat") {
            found.push("EA app");
        }
        if norm_stem.starts_with("socialclub") && lower.ends_with(".dll") {
            found.push("Rockstar Games Launcher");
        }
        let rockstar_dir = lower
            .rsplit_once('/')
            .is_some_and(|(dir, _)| dir.contains("rockstar"));
        if norm_stem == "launcher" && rockstar_dir {
            found.push("Rockstar Games Launcher");
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_map_to_labels() {
        for (path, label) in [
            ("bin/uplay_r1_loader64.dll", "Ubisoft Connect"),
            ("EOSSDK-Win64-Shipping.dll", "Epic Online Services"),
            ("PlayGTAV.exe", "Rockstar Games Launcher"),
            ("Core/Activation64.dll", "EA app"),
            (".build.info", "Battle.net"),
            ("Rockstar Games/Launcher.exe", "Rockstar Games Launcher"),
            ("EAAntiCheat.GameService.exe", "EA app"),
        ] {
            assert!(detect(path, true).contains(&label), "{path}");
        }
        assert!(detect("AdobeClient.dll", true).is_empty());
        assert!(detect("Launcher.exe", true).is_empty());
    }
}
