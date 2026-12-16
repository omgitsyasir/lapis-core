//! Overlay packs: data saying which of a game's files to replace and which to add. The
//! layering itself, with its backups and protection guard, is `lapis-fs`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, Utc};
use lapis_domain::{OverlayBinding, OverlayManifest, OverlayTextFile, ProtectionInfo};
use lapis_fs::{OverlayFile, OverlayRequest, OverlaySource};

use crate::overlay_arch::{Rules, Source, pick};
use crate::{ExtensionError, ExtensionManager, PreparedFile, Result};

/// Root folders of a game that belong to the launcher.
const SKIPPED: &[&str] = &[".lapis-vanilla", ".lancommander"];

impl ExtensionManager {
    /// Puts the binding's pack, enabled and sound, over the game in `game_root`, after
    /// verifying it again. Every file named like one of its targets is replaced, keeping the
    /// original, and its added files and the binding's extra files are written.
    pub fn apply_overlay(
        &self,
        binding: &OverlayBinding,
        game_root: &Path,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> Result<OverlayManifest> {
        self.apply_overlay_prepared(binding, game_root, protection, now, &[])
    }

    /// [`apply_overlay`](Self::apply_overlay), with the files the pack's `prepare` staged
    /// (see [`collect_prepared`](crate::collect_prepared)) laid over the game as well: a game
    /// file at one of their paths is kept and restored on strip, as for replaced files.
    pub fn apply_overlay_prepared(
        &self,
        binding: &OverlayBinding,
        game_root: &Path,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
        prepared: &[PreparedFile],
    ) -> Result<OverlayManifest> {
        let mut state = self.lock();
        let record = self.record(&binding.extension_id)?;
        if !record.enabled {
            return Err(ExtensionError::Disabled(record.id));
        }
        let package = self.require_sound(state.as_mut(), &record.id)?;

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
        // A path the pack writes too is refused by the overlay as listed twice.
        for file in prepared {
            expected.insert(file.path.to_lowercase(), file.blake3.clone());
            requested.push(OverlayFile {
                path: file.path.clone(),
                source: OverlaySource::File(file.source.clone()),
            });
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

/// What the pack puts where. Every replace match is kept. An added file that meets one
/// already listed, on one path with one source, counts once; with two sources both stay, and
/// the overlay refuses them, as it does two matches differing only in case.
pub(crate) fn pack_files(root: &Path, rules: &Rules) -> Result<Vec<(String, Source)>> {
    let (mut replaced, mut added) = matches(root, rules)?;
    let key = |(path, source): &(String, Source)| (path.to_lowercase(), source.path.clone());
    let mut seen: HashSet<_> = replaced.iter().map(key).collect();
    added.retain(|file| seen.insert(key(file)));
    replaced.extend(added);
    Ok(replaced)
}

/// The game files the replace rules match, each with the source picked for it, and the
/// files the add rules put in.
pub(crate) type Matches = (Vec<(String, Source)>, Vec<(String, Source)>);

pub(crate) fn matches(root: &Path, rules: &Rules) -> Result<Matches> {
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
                if let Some(choices) = rules.replace.get(&name) {
                    let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
                    let source = pick(&entry.path(), &path, choices)?;
                    replaced.push((path, source));
                }
                for (path, source) in rules.beside.get(&name).into_iter().flatten() {
                    added.push((format!("{prefix}{path}"), source.clone()));
                }
            }
        }
    }

    Ok((replaced, added))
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
