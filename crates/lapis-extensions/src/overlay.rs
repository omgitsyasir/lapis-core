//! Overlay packs: data saying which of a game's files to replace. The layering itself, with
//! its backups and protection guard, is `lapis-fs`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::{ExtensionKind, OverlayManifest, Permission, ProtectionInfo};
use lapis_fs::{OverlayFile, OverlayRequest, OverlaySource};

use crate::load::Package;
use crate::{ExtensionError, ExtensionManager, Result};

/// Root folders of a game that belong to the launcher.
const SKIPPED: &[&str] = &[".lapis-vanilla", ".lancommander"];

impl ExtensionManager {
    /// Puts an enabled, trusted pack over the game in `game_root`, after verifying it again.
    /// Every file named like one of its targets is replaced; the originals are kept.
    pub fn apply_overlay(
        &self,
        id: &str,
        game_root: &Path,
        protection: &ProtectionInfo,
        confirmed: bool,
        now: DateTime<Utc>,
    ) -> Result<OverlayManifest> {
        let mut state = self.lock();
        let record = self.record(id)?;
        if !record.enabled {
            return Err(ExtensionError::Disabled(record.id));
        }
        let package = self.require_trusted(state.as_mut(), &record.id)?;

        let sources = sources(&package)?;
        let files = find_targets(game_root, &sources)?;
        if files.is_empty() {
            return Err(ExtensionError::NothingToReplace(record.id));
        }

        let provider = package.manifest.id.to_ascii_lowercase();
        let written = lapis_fs::apply_overlay(
            game_root,
            &OverlayRequest {
                provider: provider.clone(),
                version: Some(package.manifest.version.clone()),
                files,
                protection: protection.clone(),
                confirmed,
                applied_at: now,
            },
        )?;

        if let Some(path) = first_mismatch(&written, &sources) {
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

struct Source {
    path: PathBuf,
    /// What the signed manifest says it holds.
    blake3: String,
}

/// The pack's replacements by lowercased target name.
fn sources(package: &Package) -> Result<HashMap<String, Source>> {
    let manifest = &package.manifest;
    let mut sources = HashMap::new();
    if manifest.kind == ExtensionKind::Overlay
        && manifest.permissions.contains(&Permission::GameFiles)
    {
        for rule in manifest.overlay.iter().flat_map(|o| &o.replace) {
            if let Some(file) = manifest.files.iter().find(|f| f.path == rule.source) {
                let source = Source {
                    path: package.folder.join(&file.path),
                    blake3: file.blake3.to_ascii_lowercase(),
                };
                sources.insert(rule.target.to_lowercase(), source);
            }
        }
    }
    if sources.is_empty() {
        return Err(ExtensionError::NotAnOverlay(manifest.id.clone()));
    }
    Ok(sources)
}

/// The game's files named like a target. Links are not followed.
fn find_targets(root: &Path, sources: &HashMap<String, Source>) -> Result<Vec<OverlayFile>> {
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = pending.pop() {
        let mut entries = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            // A name that isn't UTF-8 can't match a target or be recorded.
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                let own = prefix.is_empty() && SKIPPED.iter().any(|s| name.eq_ignore_ascii_case(s));
                if !own {
                    pending.push((entry.path(), format!("{prefix}{name}/")));
                }
            } else if kind.is_file()
                && let Some(source) = sources.get(&name.to_lowercase())
            {
                files.push(OverlayFile {
                    path: format!("{prefix}{name}"),
                    source: OverlaySource::File(source.path.clone()),
                });
            }
        }
    }
    Ok(files)
}

/// The first written file that doesn't hold what the manifest promised.
fn first_mismatch(written: &OverlayManifest, sources: &HashMap<String, Source>) -> Option<String> {
    written
        .files
        .iter()
        .find(|record| {
            let name = record.path.rsplit('/').next().unwrap_or_default();
            sources
                .get(&name.to_lowercase())
                .is_none_or(|source| source.blake3 != record.blake3)
        })
        .map(|record| record.path.clone())
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;
