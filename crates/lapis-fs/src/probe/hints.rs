//! Format markers and config files a probe walk notices: what a host can turn into rule
//! suggestions. Names only; nothing here knows achievement format ids.

/// A file or folder that tells which save or unlock format a game folder uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkerKind {
    /// A `steam_settings/` folder.
    SteamSettingsDir,
    /// `codex.ini`.
    CodexIni,
    /// `rune.ini`.
    RuneIni,
    /// `steam_emu.ini`.
    SteamEmuIni,
    /// `OnlineFix.ini`.
    OnlineFixIni,
    /// `ALI213.ini`.
    Ali213Ini,
}

/// One marker and the folder it sits in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatMarker {
    pub kind: MarkerKind,
    /// The folder holding it: relative, `/`-separated, `""` for the root.
    pub dir: String,
}

impl FormatMarker {
    /// The marker's own relative path, e.g. `sub/ALI213.ini` or `steam_settings/`.
    pub fn rel_path(&self) -> String {
        let name = match self.kind {
            MarkerKind::SteamSettingsDir => "steam_settings/",
            MarkerKind::CodexIni => "codex.ini",
            MarkerKind::RuneIni => "rune.ini",
            MarkerKind::SteamEmuIni => "steam_emu.ini",
            MarkerKind::OnlineFixIni => "OnlineFix.ini",
            MarkerKind::Ali213Ini => "ALI213.ini",
        };
        join(&self.dir, name)
    }
}

/// What one probe walk noticed beyond executables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderHints {
    /// At most 16, in walk order (shallowest first).
    pub markers: Vec<FormatMarker>,
    /// Config files near the top executable or in the root: relative, `/`-separated,
    /// shallowest first, at most 16.
    pub config_files: Vec<String>,
}

pub(crate) const MAX_MARKERS: usize = 16;
pub(crate) const MAX_CONFIG_CANDIDATES: usize = 256;
const MAX_CONFIG_FILES: usize = 16;
/// Folder levels below the executable's own folder that still count as near it.
const NEAR_LEVELS: usize = 2;
/// Folders whose files are never config candidates (compared lowercase, any level).
const SKIPPED_DIRS: &[&str] = &["steam_settings", "_commonredist", "__installer", "redist"];

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// The marker a file (or folder, `is_dir`) named `name` is, if any.
pub(crate) fn marker_kind(name: &str, is_dir: bool) -> Option<MarkerKind> {
    let n = name.to_ascii_lowercase();
    if is_dir {
        return (n == "steam_settings").then_some(MarkerKind::SteamSettingsDir);
    }
    match n.as_str() {
        "codex.ini" => Some(MarkerKind::CodexIni),
        "rune.ini" => Some(MarkerKind::RuneIni),
        "steam_emu.ini" => Some(MarkerKind::SteamEmuIni),
        "onlinefix.ini" => Some(MarkerKind::OnlineFixIni),
        "ali213.ini" => Some(MarkerKind::Ali213Ini),
        _ => None,
    }
}

/// Whether the file at `rel` (relative, `/`-separated) may be a config file.
pub(crate) fn is_config_candidate(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    let (dirs, name) = lower.rsplit_once('/').unwrap_or(("", lower.as_str()));
    if dirs.split('/').any(|d| SKIPPED_DIRS.contains(&d)) || marker_kind(name, false).is_some() {
        return false;
    }
    if name == "desktop.ini" || (name.starts_with("unins") && name.ends_with(".ini")) {
        return false;
    }
    [".ini", ".cfg", ".config"]
        .iter()
        .any(|e| name.ends_with(e))
        || matches!(name, "settings.json" | "config.json")
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn depth(rel: &str) -> usize {
    rel.matches('/').count()
}

/// Whether the config file `file` sits in the folder of `exe` or at most two levels below
/// it (both relative, `/`-separated).
pub fn near_exe(file: &str, exe: &str) -> bool {
    let exe_dir = parent(exe);
    let file_dir = parent(file);
    let below = if exe_dir.is_empty() {
        Some(file_dir)
    } else if file_dir == exe_dir {
        Some("")
    } else {
        file_dir
            .strip_prefix(exe_dir)
            .and_then(|r| r.strip_prefix('/'))
    };
    below.is_some_and(|r| r.is_empty() || r.split('/').count() <= NEAR_LEVELS)
}

/// Keeps the candidates near `top_exe` or in the root, shallowest first, at most 16.
pub(crate) fn near_config_files(candidates: &[String], top_exe: Option<&str>) -> Vec<String> {
    let mut kept: Vec<String> = candidates
        .iter()
        .filter(|rel| !rel.contains('/') || top_exe.is_some_and(|exe| near_exe(rel, exe)))
        .cloned()
        .collect();
    kept.sort_by(|a, b| depth(a).cmp(&depth(b)).then_with(|| a.cmp(b)));
    kept.truncate(MAX_CONFIG_FILES);
    kept
}
