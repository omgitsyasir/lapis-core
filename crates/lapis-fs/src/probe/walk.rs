//! One bounded walk of the folder. Never follows links, never opens files.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::Result;
use crate::markers::match_probe_anti_cheat;
use crate::paths::{is_excluded_root, read_dir, require_root};
use crate::probe::hints::{self, FormatMarker};
use crate::probe::{ProbeLimits, exclude, launchers};

#[derive(Debug, Clone)]
pub(crate) struct Found {
    /// Relative to the root, `/`-separated.
    pub rel: String,
    pub path: PathBuf,
    pub size: u64,
    pub depth: usize,
    /// A `<stem>_Data` folder sits next to it.
    pub data_dir: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Walked {
    pub exes: Vec<Found>,
    pub steam_libs: Vec<Found>,
    /// Binaries that call into Steamworks without being the game exe.
    pub consumers: Vec<Found>,
    pub anti_cheat: BTreeSet<&'static str>,
    pub launchers: BTreeSet<&'static str>,
    /// Format markers, at most 16.
    pub markers: Vec<FormatMarker>,
    /// Possible config files (relative), at most 256.
    pub configs: Vec<String>,
}

fn lower(name: &str) -> String {
    name.to_ascii_lowercase()
}

fn is_steam_lib(name: &str) -> bool {
    matches!(
        lower(name).as_str(),
        "steam_api.dll" | "steam_api64.dll" | "libsteam_api.so" | "libsteam_api.dylib"
    )
}

fn is_consumer(name: &str) -> bool {
    let n = lower(name);
    matches!(
        n.as_str(),
        "gameassembly.dll" | "com.rlabrecque.steamworks.net.dll" | "steamworks.net.dll"
    ) || (n.starts_with("facepunch.steamworks") && n.ends_with(".dll"))
}

/// Records a format marker or a config file candidate.
fn note_hints(out: &mut Walked, prefix: &str, name: &str, rel: &str, is_dir: bool) {
    if let Some(kind) = hints::marker_kind(name, is_dir) {
        if out.markers.len() < hints::MAX_MARKERS {
            let dir = prefix.trim_end_matches('/').to_owned();
            out.markers.push(FormatMarker { kind, dir });
        }
    } else if !is_dir
        && out.configs.len() < hints::MAX_CONFIG_CANDIDATES
        && hints::is_config_candidate(rel)
    {
        out.configs.push(rel.to_owned());
    }
}

pub(crate) fn walk(root: &Path, limits: &ProbeLimits) -> Result<Walked> {
    require_root(root)?;
    let mut out = Walked::default();
    let mut visited = 0usize;
    let mut queue = VecDeque::from([(root.to_path_buf(), String::new(), 0usize)]);
    while let Some((dir, prefix, depth)) = queue.pop_front() {
        let entries = match read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if depth == 0 => return Err(e),
            Err(_) => continue,
        };
        let names: BTreeSet<String> = entries
            .iter()
            .filter(|e| e.metadata.is_dir())
            .map(|e| lower(&e.name.to_string_lossy()))
            .collect();
        for entry in entries {
            let name = entry.name.to_string_lossy().into_owned();
            if depth == 0 && is_excluded_root(&name) {
                continue;
            }
            visited += 1;
            if visited > limits.max_entries {
                return Ok(out);
            }
            let kind = entry.metadata.file_type();
            if kind.is_symlink() {
                continue;
            }
            let rel = format!("{prefix}{name}");
            if let Some(vendor) = match_probe_anti_cheat(&name, !kind.is_dir()) {
                out.anti_cheat.insert(vendor);
            }
            out.launchers
                .extend(launchers::detect(&rel, !kind.is_dir()));
            note_hints(&mut out, &prefix, &name, &rel, kind.is_dir());
            if kind.is_dir() {
                if depth < limits.max_depth {
                    queue.push_back((entry.path, format!("{rel}/"), depth + 1));
                }
            } else if kind.is_file() {
                let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                let found = |data_dir| Found {
                    rel: rel.clone(),
                    path: entry.path.clone(),
                    size: entry.metadata.len(),
                    depth,
                    data_dir,
                };
                if lower(&name).ends_with(".exe") {
                    if !exclude::excluded(stem, &rel) && out.exes.len() < limits.max_exes {
                        let data_dir = names.contains(&format!("{}_data", lower(stem)));
                        out.exes.push(found(data_dir));
                    }
                } else if is_steam_lib(&name) {
                    out.steam_libs.push(found(false));
                } else if is_consumer(&name) {
                    out.consumers.push(found(false));
                }
            }
        }
    }
    Ok(out)
}
