//! Keeping what the player changed when a new build replaces an install. The retired folder
//! is only read, so running this again is safe.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lapis_domain::{GameEntity, SavePathKind, SavePathRule};
use lapis_fs::{copy_atomic, hash_file, load_tree_manifest, safe_relative_path};
use uuid::Uuid;

use crate::Result;
use crate::error::at;

const VANILLA: &str = ".lapis-vanilla";
const INSTALL_DIR: &str = "{InstallDir}";

#[derive(Debug, Default)]
struct Walk {
    /// Relative, `/`-separated paths.
    files: Vec<(String, PathBuf)>,
    /// Links, special files and unreadable names.
    skipped: Vec<PathBuf>,
}

/// Copies the player's files from `retired` into `destination`. Returns a warning for each
/// thing that could not be carried; `retired` must then be kept.
pub(crate) fn run(
    retired: &Path,
    destination: &Path,
    job: Uuid,
    mutable: &[String],
) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    let manifest = match load_tree_manifest(retired) {
        Ok(manifest) => manifest,
        Err(error) => {
            warnings.push(format!("unreadable old manifest: {error}"));
            None
        }
    };
    let base: HashMap<String, String> = manifest
        .into_iter()
        .flat_map(|m| m.files)
        .map(|f| (f.path.to_lowercase(), f.blake3))
        .collect();
    let aside = destination
        .join(VANILLA)
        .join("replaced")
        .join(job.to_string());

    let walk = walk(retired, Some(VANILLA))?;
    let mut skipped = walk.skipped;
    for (relative, old) in walk.files {
        let (_, hash) = hash_file(&old)?;
        let lower = relative.to_lowercase();
        if base.get(&lower) == Some(&hash) {
            continue;
        }
        let target = spelled(destination, &relative);
        match fs::symlink_metadata(&target) {
            Ok(found) if found.is_file() => {
                if hash_file(&target)?.1 == hash {
                    continue;
                }
                if mutable.iter().any(|prefix| is_under(&lower, prefix)) {
                    copy_atomic(&old, &target)?;
                } else {
                    copy_atomic(&old, &aside.join(&relative))?;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && !blocked(destination, &target) => {
                copy_atomic(&old, &target)?;
            }
            // Something else is in the way.
            _ => copy_atomic(&old, &aside.join(&relative))?,
        }
    }

    for kept in ["drifted", "replaced"] {
        let from = retired.join(VANILLA).join(kept);
        if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let found = walk_dir(&from)?;
        skipped.extend(found.skipped);
        for (relative, old) in found.files {
            copy_atomic(&old, &destination.join(VANILLA).join(kept).join(relative))?;
        }
    }
    warnings.extend(
        skipped
            .iter()
            .map(|path| format!("not carried over: {}", path.display())),
    );
    Ok(warnings)
}

fn walk_dir(root: &Path) -> Result<Walk> {
    walk(root, None)
}

/// Every file under `root`, without following links.
fn walk(root: &Path, skip_at_root: Option<&str>) -> Result<Walk> {
    let mut walk = Walk::default();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(at(&dir))? {
            let entry = entry.map_err(at(&dir))?;
            let path = entry.path();
            let Ok(name) = entry.file_name().into_string() else {
                walk.skipped.push(path);
                continue;
            };
            if prefix.is_empty() && skip_at_root.is_some_and(|s| name.eq_ignore_ascii_case(s)) {
                continue;
            }
            let kind = entry.file_type().map_err(at(&path))?;
            let relative = format!("{prefix}{name}");
            if kind.is_dir() {
                pending.push((path, format!("{relative}/")));
            } else if kind.is_file() {
                walk.files.push((relative, path));
            } else {
                walk.skipped.push(path);
            }
        }
    }
    walk.files.sort();
    Ok(walk)
}

/// `relative` under `root`, using the spelling already on disk where names differ in case.
fn spelled(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for segment in relative.split('/') {
        let mut next = path.join(segment);
        if fs::symlink_metadata(&next).is_err() {
            let wanted = segment.to_lowercase();
            let other = fs::read_dir(&path).ok().and_then(|entries| {
                entries
                    .flatten()
                    .find(|e| e.file_name().to_string_lossy().to_lowercase() == wanted)
            });
            if let Some(other) = other {
                next = other.path();
            }
        }
        path = next;
    }
    path
}

/// Whether something other than a folder sits where a parent of `target` should be.
fn blocked(root: &Path, target: &Path) -> bool {
    target
        .ancestors()
        .skip(1)
        .take_while(|a| *a != root)
        .any(|a| fs::symlink_metadata(a).is_ok_and(|m| !m.is_dir()))
}

fn is_under(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The lowercased folders and files inside the install that the game is expected to change.
pub(crate) fn mutable_prefixes(game: &GameEntity, delivered: &[SavePathRule]) -> Vec<String> {
    let rules = if game.save_paths.is_empty() {
        delivered
    } else {
        &game.save_paths
    };
    let saves = rules
        .iter()
        .filter(|r| r.kind == SavePathKind::File && !r.is_regex)
        .filter_map(|r| prefix(&r.path, r.working_dir.as_deref()));
    let configs = game
        .config_profiles
        .iter()
        .flat_map(|p| &p.files)
        .filter_map(|f| prefix(&f.live_path, None));
    saves.chain(configs).collect()
}

/// `None` for anything outside the install, the whole install, or a pattern.
fn prefix(path: &str, working_dir: Option<&str>) -> Option<String> {
    let path = path.replace('\\', "/");
    if path.contains(['*', '?']) {
        return None;
    }
    let joined = match path.strip_prefix(INSTALL_DIR) {
        Some(rest) if rest.starts_with('/') => rest.to_owned(),
        Some(_) => return None,
        None if !is_relative(&path) => return None,
        None => match working_dir.map(|w| w.replace('\\', "/")) {
            None => path,
            Some(dir) => match dir.strip_prefix(INSTALL_DIR) {
                Some(rest) => format!("{rest}/{path}"),
                None if is_relative(&dir) => format!("{dir}/{path}"),
                None => return None,
            },
        },
    };
    let segments: Vec<&str> = joined
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    safe_relative_path(&segments.join("/"))
        .ok()
        .map(|p| p.to_lowercase())
}

fn is_relative(path: &str) -> bool {
    !path.starts_with(['/', '%', '~', '{', '<']) && !path.contains(':')
}
