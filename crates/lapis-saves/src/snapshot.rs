//! A copy of the save files at one moment, addressed by what they contain.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_fs::{copy_atomic, hash_bytes, hash_file, remove_file_if_exists, write_atomic};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{at, bad_json};
use crate::{Result, SaveLocation, SavesError, SnapshotCategory};

const PREFIX: &str = "saves:blake3:";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotFile {
    /// The rule that found the file.
    pub rule: String,
    /// Inside the rule's folder; empty when the rule names the file itself.
    pub relative: String,
    pub size: u64,
    pub blake3: String,
    /// What kind of location the file came from; omitted for saves.
    #[serde(default, skip_serializing_if = "SnapshotCategory::is_save")]
    pub category: SnapshotCategory,
}

impl SnapshotFile {
    /// The order of files everywhere: by rule, path, then category with saves first.
    pub(crate) fn sort_key(&self) -> (&str, &str, SnapshotCategory) {
        (&self.rule, &self.relative, self.category)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Ordered by (rule, relative, category).
    pub files: Vec<SnapshotFile>,
}

impl Snapshot {
    /// `saves:blake3:{hex}` over names, sizes and contents. Times don't count. A file of
    /// another category than `save` has its category at the end of its line, so save-only
    /// snapshots keep the fingerprints they always had.
    pub fn fingerprint(&self) -> String {
        let mut files: Vec<&SnapshotFile> = self.files.iter().collect();
        files.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        let mut stream = String::from("lapis-saves-v1\n");
        for f in files {
            let mut line = format!("file\t{}\t{}\t{}\t{}", f.size, f.blake3, f.rule, f.relative);
            if !f.category.is_save() {
                line.push('\t');
                line.push_str(f.category.as_str());
            }
            line.push('\n');
            stream.push_str(&line);
        }
        format!("{PREFIX}{}", hash_bytes(stream.as_bytes()))
    }
}

/// The save files as found on disk.
#[derive(Debug, Clone, Default)]
pub struct Captured {
    pub snapshot: Snapshot,
    /// Where each file of the snapshot is, in the same order.
    pub sources: Vec<PathBuf>,
    pub newest: Option<DateTime<Utc>>,
    /// Links are not followed.
    pub skipped_links: Vec<PathBuf>,
}

pub fn capture(locations: &[SaveLocation]) -> Result<Captured> {
    let mut found = Vec::new();
    let mut captured = Captured::default();
    for location in locations {
        for (relative, path) in walk(location, &mut captured.skipped_links)? {
            let (size, blake3) = hash_file(&path)?;
            let modified = fs::metadata(&path).and_then(|m| m.modified());
            captured.newest = captured.newest.max(modified.ok().map(DateTime::from));
            let file = SnapshotFile {
                rule: location.rule.clone(),
                relative,
                size,
                blake3,
                category: location.category,
            };
            found.push((file, path));
        }
    }
    found.sort_by(|a, b| a.0.sort_key().cmp(&b.0.sort_key()));
    (captured.snapshot.files, captured.sources) = found.into_iter().unzip();
    Ok(captured)
}

/// The location's save files and the links among them, without reading any file.
pub fn list_files(location: &SaveLocation) -> Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut links = Vec::new();
    let files = walk(location, &mut links)?;
    Ok((files.into_iter().map(|(_, path)| path).collect(), links))
}

/// When the newest save file no later than `not_after` was written, without reading any
/// file. Later writes are left out altogether.
pub fn newest_write(
    locations: &[SaveLocation],
    not_after: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>> {
    let mut newest = None;
    for location in locations {
        for (_, path) in walk(location, &mut Vec::new())? {
            let modified = fs::metadata(&path).and_then(|m| m.modified());
            let modified = modified.ok().map(DateTime::<Utc>::from);
            newest = newest.max(modified.filter(|time| *time <= not_after));
        }
    }
    Ok(newest)
}

/// The location's save files, with their `/`-separated path below it. What its filter leaves
/// out never fails the walk, and subfolders it can't reach into are not opened.
pub(crate) fn walk(
    location: &SaveLocation,
    links: &mut Vec<PathBuf>,
) -> Result<Vec<(String, PathBuf)>> {
    let (filter, ignore_case) = (&location.filter, location.ignore_case);
    let selects = |relative: &str, name: &str| filter.selects(relative, name, ignore_case);
    let mut files = Vec::new();
    // The last member is false below a name that isn't UTF-8.
    let mut pending = vec![(location.path.clone(), String::new(), true)];
    while let Some((path, relative, utf8)) = pending.pop() {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(at(&path)(e)),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let descends = relative.is_empty() || filter.descends();
        if metadata.file_type().is_symlink() {
            if selects(&relative, &name) || (descends && path.is_dir()) {
                links.push(path);
            }
        } else if metadata.is_file() {
            if selects(&relative, &name) {
                if !utf8 {
                    return Err(SavesError::NonUtf8Name(path));
                }
                files.push((relative, path));
            }
        } else if metadata.is_dir() && descends {
            for entry in fs::read_dir(&path).map_err(at(&path))? {
                let entry = entry.map_err(at(&path))?;
                let raw = entry.file_name();
                let name = raw.to_string_lossy();
                // Lapis's own backups and half-written files are not saves.
                if name == ".lapis-vanilla" || name.ends_with(".lapis-tmp") {
                    continue;
                }
                let below = match relative.as_str() {
                    "" => name.into_owned(),
                    parent => format!("{parent}/{name}"),
                };
                pending.push((entry.path(), below, utf8 && raw.to_str().is_some()));
            }
        }
    }
    Ok(files)
}

/// `{store_dir}/{game_id}/`: `blobs/{blake3}` and `snapshots/{hex}.json`.
#[derive(Debug, Clone)]
pub struct SnapshotStore {
    dir: PathBuf,
}

impl SnapshotStore {
    pub fn new(store_dir: &Path, game_id: Uuid) -> Self {
        Self {
            dir: store_dir.join(game_id.to_string()),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn blob(&self, blake3: &str) -> PathBuf {
        self.dir.join("blobs").join(blake3)
    }

    fn manifest(&self, hex: &str) -> PathBuf {
        self.dir.join("snapshots").join(format!("{hex}.json"))
    }

    /// Stores the captured files and returns their fingerprint; `None` when there are none.
    pub fn save(&self, captured: &Captured) -> Result<Option<String>> {
        let snapshot = &captured.snapshot;
        if snapshot.files.is_empty() {
            return Ok(None);
        }
        for (file, source) in snapshot.files.iter().zip(&captured.sources) {
            let blob = self.blob(&file.blake3);
            if self.holds(&file.blake3)? {
                continue;
            }
            copy_atomic(source, &blob)?;
            if hash_file(&blob)?.1 != file.blake3 {
                remove_file_if_exists(&blob)?;
                return Err(SavesError::SaveChanged(source.clone()));
            }
        }
        let fingerprint = snapshot.fingerprint();
        let path = self.manifest(fingerprint.trim_start_matches(PREFIX));
        let json = serde_json::to_vec_pretty(snapshot).map_err(bad_json(&path))?;
        write_atomic(&path, &json)?;
        Ok(Some(fingerprint))
    }

    /// The snapshot with this fingerprint, checked to be what it says.
    pub fn load(&self, save_id: &str) -> Result<Snapshot> {
        let hex = save_id
            .strip_prefix(PREFIX)
            .filter(|h| is_hash(h))
            .ok_or_else(|| SavesError::MissingSnapshot(save_id.to_owned()))?;
        let path = self.manifest(hex);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(SavesError::MissingSnapshot(save_id.to_owned()));
            }
            Err(e) => return Err(at(&path)(e)),
        };
        let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(bad_json(&path))?;
        let safe = snapshot
            .files
            .iter()
            .all(|f| is_hash(&f.blake3) && is_plain_relative(&f.relative));
        if !safe || snapshot.fingerprint() != save_id {
            return Err(SavesError::CorruptSnapshot(save_id.to_owned()));
        }
        Ok(snapshot)
    }

    /// Whether the blob is there and intact.
    pub(crate) fn holds(&self, blake3: &str) -> Result<bool> {
        let blob = self.blob(blake3);
        Ok(blob.is_file() && hash_file(&blob)?.1 == blake3)
    }
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Empty, or names only: nothing that could leave the folder it is joined to.
pub(crate) fn is_plain_relative(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}
