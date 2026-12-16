//! Putting a snapshot back. The state it replaces is kept and recorded first, and a marker
//! lets an interrupted restore be finished. A restore writes the whole snapshot, but only
//! deletes what the rules select, in folders that are the game's own. No file is overwritten
//! before it is kept, whether or not the rules select it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_fs::{copy_atomic, hash_file, remove_file_if_exists, write_atomic};
use serde::{Deserialize, Serialize};

use crate::error::{at, bad_json};
use crate::lifecycle::CONFLICT_COPY;
use crate::prefix::match_case;
use crate::snapshot::{Snapshot, SnapshotFile, walk};
use crate::{Result, SaveLocation, SaveSession, SavesError, SnapshotCategory, capture};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    /// The saves had moved on from this device's last recorded state.
    pub diverged: bool,
    /// The recorded copy of what the restore replaced.
    pub preserved: Option<String>,
}

/// What finishing an interrupted restore did.
#[derive(Debug, Default)]
pub(crate) struct Finished {
    /// The save id of the changes made since the interruption, kept before overwriting.
    pub conflict_copy: Option<String>,
}

/// The state a restore is about to replace.
struct Kept {
    /// The fingerprint of what the rules select; `None` when they select nothing.
    selected: Option<String>,
    /// The stored copy, which may hold more than that, and when its newest file was written.
    saved: Option<(String, DateTime<Utc>)>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    save_id: String,
    parent: Option<String>,
    /// The folders of the rules that name the player's account, which may be another one by
    /// the time the restore is finished.
    #[serde(default)]
    folders: BTreeMap<String, PathBuf>,
}

/// A snapshot, where each of its files goes, and where each is read from.
type Plan = (Snapshot, Vec<PathBuf>, Vec<PathBuf>);

impl SaveSession<'_> {
    pub fn restore(&self, save_id: &str, now: DateTime<Utc>) -> Result<RestoreReport> {
        self.finish_restore(now)?;
        let (snapshot, targets, sources) = self.plan_restore(save_id)?;

        let kept = self.keep_current(&snapshot, &targets, now)?;
        let head = self.head()?.map(|h| h.save_id);
        let diverged = head
            .as_deref()
            .is_some_and(|head| kept.selected != self.selected_fingerprint(head));
        let preserved = match kept.saved {
            Some((id, saved_at)) if id != save_id => {
                let note = Some(CONFLICT_COPY);
                self.record(&id, head.clone(), saved_at, now, note)?;
                Some(id)
            }
            _ => None,
        };

        let marker = Marker {
            save_id: save_id.to_owned(),
            parent: preserved.clone().or(head),
            folders: self.account_folders(),
        };
        let path = self.marker();
        let json = serde_json::to_vec(&marker).map_err(bad_json(&path))?;
        write_atomic(&path, &json)?;
        self.write_restore(&snapshot, &targets, &sources)?;
        self.complete(marker, now)?;
        Ok(RestoreReport {
            diverged,
            preserved,
        })
    }

    /// Finishes a restore that was cut off, if there is one. The saves may have changed
    /// since, so they are kept and recorded before being overwritten.
    pub(crate) fn finish_restore(&self, now: DateTime<Utc>) -> Result<Finished> {
        let path = self.marker();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Finished::default()),
            Err(e) => return Err(at(&path)(e)),
        };
        let mut marker: Marker = serde_json::from_slice(&bytes).map_err(bad_json(&path))?;
        let session = self.in_folders(&marker.folders);
        let (snapshot, targets, sources) = session.plan_restore(&marker.save_id)?;
        let mut finished = Finished::default();
        if let Some((id, saved_at)) = session.keep_current(&snapshot, &targets, now)?.saved
            && id != marker.save_id
        {
            let head = self.head()?.map(|h| h.save_id);
            self.record(&id, head, saved_at, now, Some(CONFLICT_COPY))?;
            marker.parent = Some(id.clone());
            finished.conflict_copy = Some(id);
        }
        session.write_restore(&snapshot, &targets, &sources)?;
        self.complete(marker, now)?;
        Ok(finished)
    }

    /// Stores the current saves, and with them every other file that writing `incoming` to
    /// `targets` would change: the rules may have stopped selecting it since.
    fn keep_current(
        &self,
        incoming: &Snapshot,
        targets: &[PathBuf],
        now: DateTime<Utc>,
    ) -> Result<Kept> {
        let mut captured = capture(&self.locations)?;
        let files = &captured.snapshot.files;
        let selected = (!files.is_empty()).then(|| captured.snapshot.fingerprint());
        let mut exact: HashSet<PathBuf> = captured.sources.iter().cloned().collect();
        let mut folded: HashSet<String> = captured.sources.iter().map(|s| fold(s)).collect();
        for (file, target) in incoming.files.iter().zip(targets) {
            let ignore_case = self
                .locations
                .iter()
                .any(|l| l.rule == file.rule && l.category == file.category && l.ignore_case);
            let unseen = if ignore_case {
                folded.insert(fold(target))
            } else {
                exact.insert(target.clone())
            };
            if !unseen || !target.is_file() {
                continue;
            }
            let (size, blake3) = hash_file(target)?;
            if blake3 == file.blake3 {
                continue;
            }
            let modified = fs::metadata(target).and_then(|m| m.modified());
            captured.newest = captured.newest.max(modified.ok().map(DateTime::from));
            captured.snapshot.files.push(SnapshotFile {
                size,
                blake3,
                ..file.clone()
            });
            captured.sources.push(target.clone());
        }
        let files = std::mem::take(&mut captured.snapshot.files);
        let sources = std::mem::take(&mut captured.sources);
        let mut pairs: Vec<_> = files.into_iter().zip(sources).collect();
        pairs.sort_by(|a, b| a.0.sort_key().cmp(&b.0.sort_key()));
        (captured.snapshot.files, captured.sources) = pairs.into_iter().unzip();

        let saved_at = captured.newest.unwrap_or(now);
        let saved = self.snapshots.save(&captured)?.map(|id| (id, saved_at));
        Ok(Kept { selected, saved })
    }

    fn account_folders(&self) -> BTreeMap<String, PathBuf> {
        let named = self.locations.iter().filter(|l| l.rule.contains("{Store"));
        named.map(|l| (l.rule.clone(), l.path.clone())).collect()
    }

    /// This session, with the locations of `folders` moved there.
    fn in_folders(&self, folders: &BTreeMap<String, PathBuf>) -> Self {
        let mut locations = self.locations.clone();
        for location in &mut locations {
            if let Some(folder) = folders.get(&location.rule) {
                location.path.clone_from(folder);
            }
        }
        Self {
            store: self.store,
            snapshots: self.snapshots.clone(),
            locations,
            game_id: self.game_id,
            device_id: self.device_id.clone(),
        }
    }

    fn marker(&self) -> PathBuf {
        self.snapshots.dir().join("restore.json")
    }

    fn complete(&self, marker: Marker, now: DateTime<Utc>) -> Result<()> {
        let saved_at = self
            .store
            .save_entry(self.game_id, &marker.save_id)?
            .map_or(now, |e| e.saved_at);
        let note = Some("restored");
        self.record(&marker.save_id, marker.parent, saved_at, now, note)?;
        Ok(remove_file_if_exists(&self.marker())?)
    }

    /// Checks everything that can be checked before a file is written, and returns where
    /// each file of the snapshot goes.
    fn plan_restore(&self, save_id: &str) -> Result<Plan> {
        let snapshot = self.snapshots.load(save_id)?;
        let locations: HashMap<(SnapshotCategory, &str), &SaveLocation> = self
            .locations
            .iter()
            .map(|l| ((l.category, l.rule.as_str()), l))
            .collect();
        let mut targets = Vec::new();
        let mut sources = Vec::new();
        for file in &snapshot.files {
            let Some(source) = self.snapshots.locate(&file.blake3)? else {
                return Err(SavesError::CorruptBlob(self.snapshots.blob(&file.blake3)?));
            };
            sources.push(source);
            let location = locations
                .get(&(file.category, file.rule.as_str()))
                .ok_or_else(|| SavesError::UnresolvedRule(file.rule.clone()))?;
            targets.push(target(location, &file.relative)?);
        }
        Ok((snapshot, targets, sources))
    }

    fn write_restore(
        &self,
        snapshot: &Snapshot,
        targets: &[PathBuf],
        sources: &[PathBuf],
    ) -> Result<()> {
        for (source, target) in sources.iter().zip(targets) {
            copy_atomic(source, target)?;
        }
        let exact: HashSet<&PathBuf> = targets.iter().collect();
        let folded: HashSet<String> = targets.iter().map(|t| fold(t)).collect();
        // A location the snapshot has nothing for may hold saves the rule didn't reach when
        // it was taken, so it is left as it is.
        let held: HashSet<(SnapshotCategory, &str)> = snapshot
            .files
            .iter()
            .map(|f| (f.category, f.rule.as_str()))
            .collect();
        let own = |l: &&SaveLocation| !l.broad && held.contains(&(l.category, l.rule.as_str()));
        for location in self.locations.iter().filter(own) {
            for (_, path) in walk(location, &mut Vec::new())? {
                let kept = if location.ignore_case {
                    folded.contains(&fold(&path))
                } else {
                    exact.contains(&path)
                };
                if !kept {
                    remove_file_if_exists(&path)?;
                }
            }
        }
        Ok(())
    }
}

fn fold(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Where a snapshot file goes. Links inside the location are refused; the folders leading
/// to it may be links, as a Wine prefix's `Documents` often is.
fn target(location: &SaveLocation, relative: &str) -> Result<PathBuf> {
    let segments: Vec<&str> = relative.split('/').filter(|s| !s.is_empty()).collect();
    let path = if location.ignore_case {
        match_case(&location.path, segments.iter().copied())
    } else {
        segments
            .iter()
            .fold(location.path.clone(), |p, s| p.join(s))
    };
    let inside = path
        .ancestors()
        .take_while(|p| p.starts_with(&location.path));
    for part in inside {
        if fs::symlink_metadata(part).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(SavesError::SymlinkInPath(part.to_path_buf()));
        }
    }
    if path.is_dir() {
        return Err(SavesError::TargetIsDirectory(path));
    }
    Ok(path)
}
