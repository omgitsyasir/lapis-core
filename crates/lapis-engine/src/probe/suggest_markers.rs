//! Suggestions from what a probe walk noticed: achievement sources from format markers and
//! config files near the executable.

use lapis_domain::{AchievementSource, ConfigPathRule, RuleSuggestion};
use lapis_fs::{FolderHints, FormatMarker, MarkerKind, near_exe};

const INSTALL_DIR: &str = "{InstallDir}";

/// The achievement formats a marker stands for.
fn formats(kind: MarkerKind) -> &'static [&'static str] {
    match kind {
        MarkerKind::SteamSettingsDir => &["gse"],
        MarkerKind::CodexIni => &["codex"],
        MarkerKind::RuneIni => &["rune"],
        MarkerKind::SteamEmuIni => &["codex", "rune"],
        MarkerKind::OnlineFixIni => &["onlineFix"],
        MarkerKind::Ali213Ini => &["ali213"],
    }
}

/// One source per default path of each format a marker stands for. A default inside the
/// install folder is moved to the marker's folder.
pub(super) fn achievement_sources(hints: &FolderHints) -> Vec<RuleSuggestion<AchievementSource>> {
    let mut out = Vec::new();
    for marker in &hints.markers {
        let reason = format!("found {} in the install folder", marker.rel_path());
        for format in formats(marker.kind) {
            let Some(parser) = lapis_saves::achievement_parser(format) else {
                continue;
            };
            for path in parser.default_paths() {
                let rule = AchievementSource {
                    path: rebased(path, marker),
                    format: (*format).to_owned(),
                };
                out.push(RuleSuggestion::new(rule, reason.clone()));
            }
        }
    }
    out
}

fn rebased(path: &str, marker: &FormatMarker) -> String {
    match path.strip_prefix(INSTALL_DIR) {
        Some(rest) if !marker.dir.is_empty() => format!("{INSTALL_DIR}/{}{rest}", marker.dir),
        _ => path.to_owned(),
    }
}

/// `{InstallDir}/<rel>` for each config file, not snapshotted.
pub(super) fn config_paths(
    hints: &FolderHints,
    top_exe: Option<&str>,
) -> Vec<RuleSuggestion<ConfigPathRule>> {
    hints
        .config_files
        .iter()
        .map(|rel| {
            let reason = match top_exe.filter(|exe| near_exe(rel, exe)) {
                Some(exe) => format!("config file near {exe}"),
                None => "config file in the install folder".to_owned(),
            };
            let rule = ConfigPathRule {
                path: format!("{INSTALL_DIR}/{rel}"),
                snapshot: false,
            };
            RuleSuggestion::new(rule, reason)
        })
        .collect()
}
