//! Executables that are installers, crash handlers or redistributables, never the game.

/// Case-insensitive rules over the lowercase file stem: (kind, pattern).
const STEM_RULES: &[(Rule, &str)] = &[
    (Rule::Prefix, "unitycrashhandler"),
    (Rule::Prefix, "crashreport"),
    (Rule::Exact, "crashpad_handler"),
    (Rule::Prefix, "unins"),
    (Rule::Prefix, "uninstall"),
    (Rule::Prefix, "vcredist"),
    (Rule::Prefix, "vc_redist"),
    (Rule::Exact, "dxsetup"),
    (Rule::Prefix, "dotnetfx"),
    (Rule::Prefix, "ue4prereqsetup"),
    (Rule::Prefix, "ueprereqsetup"),
    (Rule::Exact, "easyanticheat_setup"),
    (Rule::Exact, "easyanticheat_eos_setup"),
    (Rule::Prefix, "beservice"),
    (Rule::Exact, "oalinst"),
];

/// Folder names whose executables are never the game.
const FOLDERS: &[&str] = &[
    "redist",
    "_commonredist",
    "__installer",
    "support",
    "directx",
];

#[derive(Clone, Copy)]
enum Rule {
    Prefix,
    Exact,
}

/// Whether the executable `rel_path` (`/`-separated) with file stem `stem` is skipped.
pub(crate) fn excluded(stem: &str, rel_path: &str) -> bool {
    let stem = stem.to_ascii_lowercase();
    let by_name = STEM_RULES.iter().any(|(rule, pattern)| match rule {
        Rule::Prefix => stem.starts_with(pattern),
        Rule::Exact => stem == *pattern,
    }) || (stem.starts_with("ndp") && stem.contains("-kb"))
        || (stem.starts_with("physx") && stem.contains("setup"))
        || (stem.starts_with("steam") && stem.contains("setup"));
    by_name || in_excluded_folder(rel_path)
}

fn in_excluded_folder(rel_path: &str) -> bool {
    let mut segments: Vec<&str> = rel_path.split('/').collect();
    segments.pop();
    segments
        .iter()
        .any(|s| FOLDERS.iter().any(|f| s.eq_ignore_ascii_case(f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installers_and_redistributables_are_excluded() {
        for (stem, path) in [
            ("UnityCrashHandler64", "UnityCrashHandler64.exe"),
            ("unins000", "unins000.exe"),
            ("vcredist_x64", "_CommonRedist/vcredist_x64.exe"),
            ("NDP472-KB4054530-x86-x64-AllOS-ENU", "a.exe"),
            ("PhysX-9.13-SystemSoftware-Setup", "a.exe"),
            ("Game", "Redist/Game.exe"),
            ("BEService_x64", "BEService_x64.exe"),
        ] {
            assert!(excluded(stem, path), "{path}");
        }
    }

    #[test]
    fn launcher_like_and_plain_names_are_kept() {
        assert!(!excluded("Game Launcher", "Game Launcher.exe"));
        assert!(!excluded("Game", "bin/Game.exe"));
    }
}
