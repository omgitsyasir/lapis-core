//! Bounded offline Steam game facts: App ID, build ID, clean/emulated variant, DLC IDs,
//! PE architecture, and engine fingerprint. Reads small text/header files only.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use lapis_domain::GameVariant;

use crate::probe::pe_header::read_header;

const MAX_TEXT_BYTES: u64 = 256 * 1024;
const MAX_ACF_SCAN: usize = 512;

/// Offline facts gathered without network access or running any binaries.
#[derive(Debug, Default)]
pub(crate) struct OfflineSteamFacts {
    pub detected_app_id: Option<String>,
    pub app_id_source: Option<String>,
    pub build_id: Option<String>,
    pub variant: Option<GameVariant>,
    pub detected_dlc_ids: Vec<String>,
    pub architecture: Option<String>,
    pub engine: Option<String>,
}

const EMULATOR_MARKERS: &[&str] = &[
    "steam_settings",
    "steam_emu.ini",
    "smartsteamemu.ini",
    "codex.ini",
    "tenoke.ini",
    "flt.ini",
    "rld.ini",
    "skidrow.ini",
    "coldclientloader.ini",
    "steam_api64_o.dll",
    "steam_api_o.dll",
    "steam_api64.bak",
    "onlinefix.ini",
    "onlinefix64.dll",
];

const UNLOCKER_MARKERS: &[&str] = &[
    "cream_api.ini",
    "smokeapi.config.json",
    "koaloader.config.json",
];

const APP_ID_INIS: &[&str] = &[
    "steam_emu.ini",
    "smartsteamemu.ini",
    "codex.ini",
    "tenoke.ini",
    "flt.ini",
    "rld.ini",
    "skidrow.ini",
    "coldclientloader.ini",
];

/// Gathers offline Steam/PE/engine facts for `root` and optional `top_exe`.
pub(crate) fn analyze(root: &Path, top_exe: Option<&Path>) -> OfflineSteamFacts {
    let mut facts = OfflineSteamFacts::default();
    let mut dlc_ids = BTreeSet::new();

    if let Some(exe) = top_exe {
        facts.architecture = read_architecture(exe);
    }

    let search_dirs = collect_search_dirs(root, top_exe);

    // 1. Authoritative Steam appmanifest_*.acf (when inside steamapps/common/<dir>).
    if let Some(acf) = read_steam_appmanifest(root) {
        facts.detected_app_id = Some(acf.app_id);
        facts.app_id_source = Some("appmanifest".to_owned());
        facts.build_id = acf.build_id;
        dlc_ids.extend(acf.depot_ids);
    }

    // 2. steam_appid.txt (root, steam_settings/, or beside top exe).
    if facts.detected_app_id.is_none() {
        for dir in &search_dirs {
            for rel in ["steam_appid.txt", "steam_settings/steam_appid.txt"] {
                let path = dir.join(rel);
                if let Some(id) = read_small_text(&path).and_then(|t| parse_appid_txt(&t)) {
                    facts.detected_app_id = Some(id);
                    facts.app_id_source = Some(rel.to_owned());
                    break;
                }
            }
            if facts.detected_app_id.is_some() {
                break;
            }
        }
    }

    // 3. Common emulator INI files for AppId and DLC entries.
    let mut emu_markers = BTreeSet::new();
    let mut unlocker_markers = BTreeSet::new();
    for dir in &search_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            let path = entry.path();

            if EMULATOR_MARKERS.contains(&lower.as_str()) {
                emu_markers.insert(name.clone());
            } else if UNLOCKER_MARKERS.contains(&lower.as_str()) {
                unlocker_markers.insert(name.clone());
            }

            if facts.detected_app_id.is_none()
                && APP_ID_INIS.contains(&lower.as_str())
                && path.is_file()
                && let Some(id) = read_small_text(&path).and_then(|t| parse_ini_app_id(&t))
            {
                facts.detected_app_id = Some(id);
                facts.app_id_source = Some(name);
            }

            if matches!(lower.as_str(), "cream_api.ini" | "steam_emu.ini")
                && path.is_file()
                && let Some(text) = read_small_text(&path)
            {
                dlc_ids.extend(parse_ini_dlc_ids(&text));
            }
        }

        let dlc_txt = dir.join("steam_settings").join("DLC.txt");
        if dlc_txt.is_file()
            && let Some(text) = read_small_text(&dlc_txt)
        {
            dlc_ids.extend(parse_dlc_txt(&text));
        }
    }

    if !emu_markers.is_empty() {
        let mut all: Vec<String> = emu_markers.into_iter().collect();
        all.extend(unlocker_markers);
        facts.variant = Some(GameVariant {
            kind: "emulated".to_owned(),
            markers: all,
        });
    } else if !unlocker_markers.is_empty() {
        facts.variant = Some(GameVariant {
            kind: "dlc-unlocker".to_owned(),
            markers: unlocker_markers.into_iter().collect(),
        });
    } else {
        facts.variant = Some(GameVariant {
            kind: "unknown".to_owned(),
            markers: Vec::new(),
        });
    }

    facts.detected_dlc_ids = dlc_ids.into_iter().collect();
    facts.engine = detect_engine(root, top_exe);
    facts
}

fn collect_search_dirs(root: &Path, top_exe: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![root.to_path_buf()];
    if let Some(exe_dir) = top_exe.and_then(Path::parent)
        && exe_dir != root
    {
        dirs.push(exe_dir.to_path_buf());
    }
    dirs
}

fn read_small_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TEXT_BYTES {
        return None;
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .ok()?
        .take(MAX_TEXT_BYTES)
        .read_to_end(&mut buf)
        .ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn read_architecture(exe: &Path) -> Option<String> {
    let mut file = File::open(exe).ok()?;
    let header = read_header(&mut file)?;
    match header.machine {
        0x014c => Some("x86".to_owned()),
        0x8664 => Some("x64".to_owned()),
        0xaa64 => Some("arm64".to_owned()),
        _ => None,
    }
}

fn is_numeric_id(raw: &str) -> bool {
    !raw.is_empty() && raw.len() <= 12 && raw.bytes().all(|b| b.is_ascii_digit()) && raw != "0"
}

fn parse_appid_txt(text: &str) -> Option<String> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    let token = trimmed.split_whitespace().next()?;
    is_numeric_id(token).then(|| token.to_owned())
}

fn parse_ini_app_id(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        if k.trim().eq_ignore_ascii_case("appid") {
            let val = v.trim().trim_matches('"');
            if is_numeric_id(val) {
                return Some(val.to_owned());
            }
        }
    }
    None
}

fn parse_dlc_txt(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let id = trimmed
            .split_once('=')
            .map(|(k, _)| k)
            .unwrap_or(trimmed)
            .trim();
        if is_numeric_id(id) {
            out.insert(id.to_owned());
        }
    }
    out
}

fn parse_ini_dlc_ids(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut in_dlc = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_dlc = trimmed[1..trimmed.len() - 1].eq_ignore_ascii_case("dlc");
            continue;
        }
        if in_dlc
            && let Some((k, _)) = trimmed.split_once('=')
            && is_numeric_id(k.trim())
        {
            out.insert(k.trim().to_owned());
        }
    }
    out
}

struct AcfInfo {
    app_id: String,
    build_id: Option<String>,
    depot_ids: BTreeSet<String>,
}

fn read_steam_appmanifest(root: &Path) -> Option<AcfInfo> {
    let dir_name = root.file_name()?.to_str()?;
    let common = root.parent()?;
    if !common.file_name()?.to_str()?.eq_ignore_ascii_case("common") {
        return None;
    }
    let steamapps = common.parent()?;
    let entries = std::fs::read_dir(steamapps).ok()?;
    for entry in entries.flatten().take(MAX_ACF_SCAN) {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if !lower.starts_with("appmanifest_") || !lower.ends_with(".acf") {
            continue;
        }
        let Some(text) = read_small_text(&entry.path()) else {
            continue;
        };
        if let Some(info) = parse_acf(&text, dir_name) {
            return Some(info);
        }
    }
    None
}

fn vdf_kv(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.split('"');
    let _ = parts.next()?;
    let key = parts.next()?;
    let _ = parts.next()?;
    let val = parts.next()?;
    Some((key, val))
}

fn parse_acf(text: &str, expected_installdir: &str) -> Option<AcfInfo> {
    let mut app_id = None;
    let mut installdir = None;
    let mut build_id = None;
    let mut depot_ids = BTreeSet::new();
    let mut depth: usize = 0;
    let mut in_depots = false;
    let mut pending_section: Option<String> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "{" {
            depth += 1;
            if depth == 2
                && pending_section
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("installeddepots"))
            {
                in_depots = true;
            }
            pending_section = None;
            continue;
        }
        if trimmed == "}" {
            if depth == 2 {
                in_depots = false;
            }
            depth = depth.saturating_sub(1);
            continue;
        }
        if let Some((k, v)) = vdf_kv(trimmed) {
            if depth == 1 {
                if k.eq_ignore_ascii_case("appid") && is_numeric_id(v) {
                    app_id = Some(v.to_owned());
                } else if k.eq_ignore_ascii_case("installdir") {
                    installdir = Some(v.to_owned());
                } else if k.eq_ignore_ascii_case("buildid") && is_numeric_id(v) {
                    build_id = Some(v.to_owned());
                }
            }
        } else if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
            let key = &trimmed[1..trimmed.len() - 1];
            if depth == 1 {
                pending_section = Some(key.to_owned());
            } else if depth == 2 && in_depots && is_numeric_id(key) {
                depot_ids.insert(key.to_owned());
            }
        }
    }

    if installdir.is_some_and(|d| d.eq_ignore_ascii_case(expected_installdir)) {
        Some(AcfInfo {
            app_id: app_id?,
            build_id,
            depot_ids,
        })
    } else {
        None
    }
}

fn detect_engine(root: &Path, top_exe: Option<&Path>) -> Option<String> {
    if root.join("UnityPlayer.dll").is_file()
        || top_exe
            .and_then(Path::parent)
            .is_some_and(|d| d.join("UnityPlayer.dll").is_file())
    {
        return Some("Unity".to_owned());
    }
    if root.join("Engine").is_dir()
        && top_exe
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().contains("shipping"))
    {
        return Some("Unreal".to_owned());
    }
    if root.join("renpy").is_dir() {
        return Some("Ren'Py".to_owned());
    }
    if root.join("www").is_dir() && root.join("nw.dll").is_file() {
        return Some("RPG Maker".to_owned());
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        let mut has_data_dir = false;
        let mut has_pck = false;
        let mut has_uproject = false;
        for entry in entries.flatten().take(256) {
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let path = entry.path();
            if path.is_dir() && lower.ends_with("_data") {
                has_data_dir = true;
            } else if path.is_file() && lower.ends_with(".pck") {
                has_pck = true;
            } else if path.is_file() && lower.ends_with(".uproject") {
                has_uproject = true;
            }
        }
        if has_data_dir {
            return Some("Unity".to_owned());
        }
        if has_uproject {
            return Some("Unreal".to_owned());
        }
        if has_pck {
            return Some("Godot".to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_appid_txt_and_ini() {
        assert_eq!(parse_appid_txt("\u{feff}367520\n"), Some("367520".into()));
        assert_eq!(parse_appid_txt("0"), None);
        assert_eq!(
            parse_ini_app_id("[Settings]\nAppId=1091500\nUserName=Player\n"),
            Some("1091500".into())
        );
    }

    #[test]
    fn parses_dlc_lists() {
        let dlc_txt = "# comment\n12345=Soundtrack\n67890=Expansion\nbad=line\n";
        let set = parse_dlc_txt(dlc_txt);
        assert!(set.contains("12345"));
        assert!(set.contains("67890"));
        assert_eq!(set.len(), 2);

        let ini = "[steam]\nAppId=100\n[DLC]\n555 = Bonus Map\n[other]\n999 = Nope\n";
        let ini_set = parse_ini_dlc_ids(ini);
        assert_eq!(ini_set.into_iter().collect::<Vec<_>>(), vec!["555"]);
    }

    #[test]
    fn parses_appmanifest_acf() {
        let acf = r#"
"AppState"
{
	"appid"		"504230"
	"installdir"		"Celeste"
	"buildid"		"12345678"
	"InstalledDepots"
	{
		"504231"
		{
			"manifest"		"111"
		}
		"504232"
		{
			"manifest"		"222"
		}
	}
}
"#;
        let info = parse_acf(acf, "Celeste").expect("matching installdir");
        assert_eq!(info.app_id, "504230");
        assert_eq!(info.build_id.as_deref(), Some("12345678"));
        assert_eq!(info.depot_ids.len(), 2);
        assert!(parse_acf(acf, "OtherGame").is_none());
    }
}
