//! Putting a snapshot back. The state it replaces is kept and recorded first, and a marker
//! lets an interrupted restore be finished.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_fs::{copy_atomic, remove_file_if_exists, write_atomic};
use serde::{Deserialize, Serialize};

use crate::error::{at, bad_json};
use crate::prefix::match_case;
use crate::snapshot::{Snapshot, walk};
use crate::{Result, SaveLocation, SaveSession, SavesError};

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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    save_id: String,
    parent: Option<String>,
}

impl SaveSession<'_> {
    pub fn restore(&self, save_id: &str, now: DateTime<Utc>) -> Result<RestoreReport> {
        self.finish_restore(now)?;
        let (snapshot, targets) = self.plan_restore(save_id)?;

        let current = self.snapshot_now(now)?.saved;
        let head = self.head()?.map(|h| h.save_id);
        let current_id = current.as_ref().map(|(id, _)| id.as_str());
        let diverged = head.is_some() && current_id != head.as_deref();
        let preserved = match current {
            Some((id, saved_at)) if id != save_id => {
                let note = Some("conflict copy");
                self.record(&id, head.clone(), saved_at, now, note)?;
                Some(id)
            }
            _ => None,
        };

        let marker = Marker {
            save_id: save_id.to_owned(),
            parent: preserved.clone().or(head),
        };
        let path = self.marker();
        let json = serde_json::to_vec(&marker).map_err(bad_json(&path))?;
        write_atomic(&path, &json)?;
        self.write_restore(&snapshot, &targets)?;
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
        let (snapshot, targets) = self.plan_restore(&marker.save_id)?;
        let mut finished = Finished::default();
        if let Some((id, saved_at)) = self.snapshot_now(now)?.saved
            && id != marker.save_id
        {
            let head = self.head()?.map(|h| h.save_id);
            self.record(&id, head, saved_at, now, Some("conflict copy"))?;
            marker.parent = Some(id.clone());
            finished.conflict_copy = Some(id);
        }
        self.write_restore(&snapshot, &targets)?;
        self.complete(marker, now)?;
        Ok(finished)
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
    fn plan_restore(&self, save_id: &str) -> Result<(Snapshot, Vec<PathBuf>)> {
        let snapshot = self.snapshots.load(save_id)?;
        let locations: HashMap<&str, &SaveLocation> = self
            .locations
            .iter()
            .map(|l| (l.rule.as_str(), l))
            .collect();
        let mut targets = Vec::new();
        for file in &snapshot.files {
            if !self.snapshots.holds(&file.blake3)? {
                return Err(SavesError::CorruptBlob(self.snapshots.blob(&file.blake3)));
            }
            let location = locations
                .get(file.rule.as_str())
                .ok_or_else(|| SavesError::UnresolvedRule(file.rule.clone()))?;
            targets.push(target(location, &file.relative)?);
        }
        Ok((snapshot, targets))
    }

    fn write_restore(&self, snapshot: &Snapshot, targets: &[PathBuf]) -> Result<()> {
        for (file, target) in snapshot.files.iter().zip(targets) {
            copy_atomic(&self.snapshots.blob(&file.blake3), target)?;
        }
        let exact: HashSet<&PathBuf> = targets.iter().collect();
        let folded: HashSet<String> = targets.iter().map(|t| fold(t)).collect();
        for location in self.locations.iter().filter(|l| !l.broad) {
            for (_, path) in walk(&location.path, &mut Vec::new())? {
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
