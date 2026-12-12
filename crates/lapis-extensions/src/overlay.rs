//! Overlay packs: data saying which of a game's files to replace and which to add. The
//! layering itself, with its backups and protection guard, is `lapis-fs`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::{
    ExtensionKind, OverlayBinding, OverlayManifest, OverlayTextFile, Permission, ProtectionInfo,
};
use lapis_fs::{OverlayFile, OverlayRequest, OverlaySource};

use crate::load::Package;
use crate::{ExtensionError, ExtensionManager, Result};

/// Root folders of a game that belong to the launcher.
const SKIPPED: &[&str] = &[".lapis-vanilla", ".lancommander"];

impl ExtensionManager {
    /// Puts the binding's pack, enabled and trusted, over the game in `game_root`, after
    /// verifying it again. Every file named like one of its targets is replaced, keeping the
    /// original, and its added files and the binding's extra files are written.
    pub fn apply_overlay(
        &self,
        binding: &OverlayBinding,
        game_root: &Path,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> Result<OverlayManifest> {
        let mut state = self.lock();
        let record = self.record(&binding.extension_id)?;
        if !record.enabled {
            return Err(ExtensionError::Disabled(record.id));
        }
        let package = self.require_trusted(state.as_mut(), &record.id)?;

        let rules = Rules::of(&package)?;
        let files = pack_files(game_root, &rules)?;
        if files.is_empty() {
            return Err(ExtensionError::NothingToReplace(record.id));
        }
        // What each written path has to hold, by lowercased path.
        let mut expected: HashMap<String, String> = files
            .iter()
            .map(|(path, source)| (path.to_lowercase(), source.blake3.clone()))
            .collect();
        let mut requested: Vec<OverlayFile> = files
            .into_iter()
            .map(|(path, source)| OverlayFile {
                path,
                source: OverlaySource::File(source.path),
            })
            .collect();
        for file in &binding.extra_files {
            requested.push(extra_file(file, &mut expected)?);
        }

        let provider = package.manifest.id.to_ascii_lowercase();
        let written = lapis_fs::apply_overlay(
            game_root,
            &OverlayRequest {
                provider: provider.clone(),
                version: Some(package.manifest.version.clone()),
                files: requested,
                protection: protection.clone(),
                confirmed: binding.confirmed,
                applied_at: now,
            },
        )?;

        if let Some(path) = first_mismatch(&written, &expected) {
            lapis_fs::strip_overlay(game_root, &provider)?;
            return Err(ExtensionError::SourceChanged(path));
        }
        Ok(written)
    }

    /// Takes the pack off a game again. Works whatever has happened to the pack since.
    pub fn remove_overlay(&self, id: &str, game_root: &Path) -> Result<()> {
        let _serialised = self.lock();
        Ok(lapis_fs::strip_overlay(
            game_root,
            &id.to_ascii_lowercase(),
        )?)
    }
}

#[derive(Clone)]
struct Source {
    path: PathBuf,
    /// What the signed manifest says it holds.
    blake3: String,
}

/// The pack's rules, with their sources found among its files.
struct Rules {
    /// By lowercased target name.
    replace: HashMap<String, Source>,
    /// Added at the path, whatever the game holds.
    at_root: Vec<(String, Source)>,
    /// By lowercased neighbour name.
    beside: HashMap<String, Vec<(String, Source)>>,
}

impl Rules {
    fn of(package: &Package) -> Result<Self> {
        let manifest = &package.manifest;
        let mut rules = Self {
            replace: HashMap::new(),
            at_root: Vec::new(),
            beside: HashMap::new(),
        };
        let allowed = manifest.kind == ExtensionKind::Overlay
            && manifest.permissions.contains(&Permission::GameFiles);
        let source = |named: &str| {
            let file = manifest.files.iter().find(|f| f.path == named)?;
            Some(Source {
                path: package.folder.join(&file.path),
                blake3: file.blake3.to_ascii_lowercase(),
            })
        };
        for overlay in manifest.overlay.iter().filter(|_| allowed) {
            for rule in &overlay.replace {
                if let Some(source) = source(&rule.source) {
                    rules.replace.insert(rule.target.to_lowercase(), source);
                }
            }
            for rule in &overlay.add {
                let Some(source) = source(&rule.source) else {
                    continue;
                };
                let added = (rule.path.clone(), source);
                match &rule.beside {
                    Some(name) => {
                        let found = rules.beside.entry(name.to_lowercase()).or_default();
                        found.push(added);
                    }
                    None => rules.at_root.push(added),
                }
            }
        }
        if rules.replace.is_empty() && rules.at_root.is_empty() && rules.beside.is_empty() {
            return Err(ExtensionError::NotAnOverlay(manifest.id.clone()));
        }
        Ok(rules)
    }
}

/// What the pack puts where. Every replace match is kept. An added file that meets one
/// already listed, on one path with one source, counts once; with two sources both stay, and
/// the overlay refuses them, as it does two matches differing only in case.
fn pack_files(root: &Path, rules: &Rules) -> Result<Vec<(String, Source)>> {
    let mut replaced = Vec::new();
    let mut added = rules.at_root.clone();
    let mut pending = vec![(root.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = pending.pop() {
        let mut entries = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            // A name that isn't UTF-8 can't match a rule or be recorded.
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                let own = prefix.is_empty() && SKIPPED.iter().any(|s| name.eq_ignore_ascii_case(s));
                if !own {
                    pending.push((entry.path(), format!("{prefix}{name}/")));
                }
            } else if kind.is_file() {
                let name = name.to_lowercase();
                if let Some(source) = rules.replace.get(&name) {
                    let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
                    replaced.push((path, source.clone()));
                }
                for (path, source) in rules.beside.get(&name).into_iter().flatten() {
                    added.push((format!("{prefix}{path}"), source.clone()));
                }
            }
        }
    }

    let key = |(path, source): &(String, Source)| (path.to_lowercase(), source.path.clone());
    let mut seen: HashSet<_> = replaced.iter().map(key).collect();
    added.retain(|file| seen.insert(key(file)));
    replaced.extend(added);
    Ok(replaced)
}

/// One of the binding's own files, noting what it has to hold.
fn extra_file(
    file: &OverlayTextFile,
    expected: &mut HashMap<String, String>,
) -> Result<OverlayFile> {
    let path = lapis_fs::safe_overlay_path(&file.path)?;
    let bytes = file.text.clone().into_bytes();
    // A path the pack writes too is refused by the overlay, so nothing is overwritten here.
    expected.insert(path.to_lowercase(), lapis_fs::hash_bytes(&bytes));
    Ok(OverlayFile {
        path,
        source: OverlaySource::Bytes(bytes),
    })
}

/// The first written file that doesn't hold what was promised.
fn first_mismatch(written: &OverlayManifest, expected: &HashMap<String, String>) -> Option<String> {
    written
        .files
        .iter()
        .find(|record| expected.get(&record.path.to_lowercase()) != Some(&record.blake3))
        .map(|record| record.path.clone())
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
