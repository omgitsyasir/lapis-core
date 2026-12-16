//! The saves of one game around a launch.
//!
//! Order at launch: [`SaveSession::pre_launch`], then [`crate::apply_profile`]. After the game
//! exits: [`crate::restore_profile`], then [`SaveSession::post_exit`]. Save fingerprints
//! therefore always see the host's own config, never a swapped-in profile.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::SaveLineageEntry;
use lapis_store::Store;
use uuid::Uuid;

use crate::{Result, SaveLocation, Snapshot, SnapshotFile, SnapshotStore, capture};

/// Who holds the states recorded here.
pub const LOCAL_PROVIDER: &str = "local";
/// The note on a state set aside because a restore was about to replace it.
pub(crate) const CONFLICT_COPY: &str = "conflict copy";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchChange {
    NoSaves,
    FirstSeen,
    Unchanged,
    ChangedOutside,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreLaunch {
    /// Pass to [`SaveSession::post_exit`].
    pub fingerprint: Option<String>,
    pub change: LaunchChange,
    /// Links among the saves, which are not followed and so not in the snapshot.
    pub skipped_links: Vec<PathBuf>,
    /// The save id kept while finishing an interrupted restore.
    pub conflict_copy: Option<String>,
}

/// The saves as just stored.
pub(crate) struct State {
    /// Their fingerprint and when the newest was written; `None` when there are none.
    pub saved: Option<(String, DateTime<Utc>)>,
    pub skipped_links: Vec<PathBuf>,
}

/// One game's saves on this device.
#[derive(Debug)]
pub struct SaveSession<'a> {
    pub(crate) store: &'a Store,
    pub(crate) snapshots: SnapshotStore,
    pub(crate) locations: Vec<SaveLocation>,
    pub(crate) game_id: Uuid,
    pub(crate) device_id: String,
}

impl<'a> SaveSession<'a> {
    pub fn new(
        store: &'a Store,
        store_dir: &Path,
        game_id: Uuid,
        device_id: impl Into<String>,
        locations: Vec<SaveLocation>,
    ) -> Self {
        Self {
            store,
            snapshots: SnapshotStore::new(store_dir, game_id),
            locations,
            game_id,
            device_id: device_id.into(),
        }
    }

    /// Records saves that are new, or were changed while Lapis wasn't watching. Finishes an
    /// interrupted restore first. Files in locations the last launch didn't cover (a new
    /// rule, config or emulator saves) become the baseline without counting as a change.
    pub fn pre_launch(&self, now: DateTime<Utc>) -> Result<PreLaunch> {
        let conflict_copy = self.finish_restore(now)?.conflict_copy;
        let State {
            saved,
            skipped_links,
        } = self.snapshot_now(now)?;
        let Some((fingerprint, saved_at)) = saved else {
            return Ok(PreLaunch {
                fingerprint: None,
                change: LaunchChange::NoSaves,
                skipped_links,
                conflict_copy,
            });
        };
        let change = match self.head()? {
            None => {
                self.record(&fingerprint, None, saved_at, now, Some("first seen"))?;
                LaunchChange::FirstSeen
            }
            Some(head) if self.selects_the_same(&head.save_id, &fingerprint) => {
                LaunchChange::Unchanged
            }
            Some(head) if self.only_newly_covered(&head.save_id, &fingerprint)? => {
                let note = Some("newly covered");
                self.record(&fingerprint, Some(head.save_id), saved_at, now, note)?;
                LaunchChange::Unchanged
            }
            Some(head) => {
                let note = Some("changed outside Lapis");
                self.record(&fingerprint, Some(head.save_id), saved_at, now, note)?;
                LaunchChange::ChangedOutside
            }
        };
        self.keep_coverage(&fingerprint);
        Ok(PreLaunch {
            fingerprint: Some(fingerprint),
            change,
            skipped_links,
            conflict_copy,
        })
    }

    /// Records what the game left, if it differs from `before`. Returns the new save id.
    pub fn post_exit(&self, before: Option<&str>, now: DateTime<Utc>) -> Result<Option<String>> {
        let Some((fingerprint, saved_at)) = self.snapshot_now(now)?.saved else {
            return Ok(None);
        };
        if before == Some(fingerprint.as_str()) {
            return Ok(None);
        }
        // What the rules selected of the head isn't a recorded save, so the head stands for it.
        let parent = match before {
            Some(before) => Some(match self.head()? {
                Some(head) if self.selects_the_same(&head.save_id, before) => head.save_id,
                _ => before.to_owned(),
            }),
            None => None,
        };
        self.record(&fingerprint, parent, saved_at, now, None)?;
        Ok(Some(fingerprint))
    }

    /// Records the saves as they are while the game runs, unless the head already selects
    /// the same. Returns the new save id. No interrupted restore is finished: that would
    /// change files under a running game.
    pub fn flush(&self, now: DateTime<Utc>) -> Result<Option<String>> {
        let Some((fingerprint, saved_at)) = self.snapshot_now(now)?.saved else {
            return Ok(None);
        };
        let parent = match self.head()? {
            Some(head) if self.selects_the_same(&head.save_id, &fingerprint) => return Ok(None),
            head => head.map(|head| head.save_id),
        };
        self.record(&fingerprint, parent, saved_at, now, Some("mid-run"))?;
        Ok(Some(fingerprint))
    }

    /// Whether the file at `path` is, or would be, one of the saves.
    pub fn selects(&self, path: &Path) -> bool {
        self.locations.iter().any(|location| {
            let Some(relative) = below(&location.path, path, location.ignore_case) else {
                return false;
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            location
                .filter
                .selects(&relative, &name, location.ignore_case)
        })
    }

    fn selects_the_same(&self, save_id: &str, fingerprint: &str) -> bool {
        self.selected_fingerprint(save_id).as_deref() == Some(fingerprint)
    }

    /// The fingerprint a stored save has under the rules as they are now, which may select
    /// less than when it was taken: `None` when they select none of it. A save whose
    /// snapshot can't be loaded is known only by its id.
    pub(crate) fn selected_fingerprint(&self, save_id: &str) -> Option<String> {
        let Ok(mut snapshot) = self.snapshots.load(save_id) else {
            return Some(save_id.to_owned());
        };
        snapshot.files.retain(|file| self.selects_file(file));
        (!snapshot.files.is_empty()).then(|| snapshot.fingerprint())
    }

    pub(crate) fn selects_file(&self, file: &SnapshotFile) -> bool {
        self.locations.iter().any(|location| {
            let name = match file.relative.rsplit('/').next() {
                Some(name) if !name.is_empty() => name.to_owned(),
                _ => location
                    .path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            };
            location.rule == file.rule
                && location.category == file.category
                && location
                    .filter
                    .selects(&file.relative, &name, location.ignore_case)
        })
    }

    /// Stores the current saves.
    pub(crate) fn snapshot_now(&self, now: DateTime<Utc>) -> Result<State> {
        let captured = capture(&self.locations)?;
        let saved_at = captured.newest.unwrap_or(now);
        Ok(State {
            saved: self.snapshots.save(&captured)?.map(|id| (id, saved_at)),
            skipped_links: captured.skipped_links,
        })
    }

    /// The latest state recorded by this device.
    pub(crate) fn head(&self) -> Result<Option<SaveLineageEntry>> {
        let device = Some(self.device_id.as_str());
        Ok(self.store.save_head_for_device(self.game_id, device)?)
    }

    pub(crate) fn record(
        &self,
        save_id: &str,
        parent: Option<String>,
        saved_at: DateTime<Utc>,
        now: DateTime<Utc>,
        note: Option<&str>,
    ) -> Result<()> {
        let (entry, snapshot) = self.lineage_entry(save_id, parent, saved_at, now, note);
        match snapshot {
            Some(snapshot) => {
                let manifest = self.snapshots.put_manifest(&snapshot)?;
                self.store.append_local_save(&entry, &manifest)?;
            }
            None => {
                self.store.append_save(&entry)?;
            }
        }
        Ok(())
    }

    /// The lineage entry for a state of this device, and its snapshot when it can be loaded.
    pub(crate) fn lineage_entry(
        &self,
        save_id: &str,
        parent: Option<String>,
        saved_at: DateTime<Utc>,
        now: DateTime<Utc>,
        note: Option<&str>,
    ) -> (SaveLineageEntry, Option<Snapshot>) {
        let size = |s: &Snapshot| s.files.iter().fold(0, |t, f| f.size.saturating_add(t));
        let snapshot = self.snapshots.load(save_id).ok();
        let entry = SaveLineageEntry {
            game_id: self.game_id,
            provider: LOCAL_PROVIDER.to_owned(),
            save_id: save_id.to_owned(),
            parent_save_id: parent,
            device_id: Some(self.device_id.clone()),
            saved_at,
            recorded_at: now,
            note: note.map(str::to_owned),
            label: None,
            size_bytes: snapshot.as_ref().map(size),
            conflict: note == Some(CONFLICT_COPY),
            reason: None,
            categories: Vec::new(),
        };
        (entry, snapshot)
    }
}

/// The `/`-separated path of `path` below `base`, empty when they are the same; `None` when
/// it isn't under it or a save walk would never reach it.
fn below(base: &Path, path: &Path, ignore_case: bool) -> Option<String> {
    let fold = |part: std::path::Component<'_>| {
        let text = part.as_os_str().to_string_lossy();
        if ignore_case {
            text.to_lowercase()
        } else {
            text.into_owned()
        }
    };
    let mut parts = path.components();
    for wanted in base.components() {
        if parts.next().map(fold) != Some(fold(wanted)) {
            return None;
        }
    }
    let parts: Vec<_> = parts.map(|p| p.as_os_str().to_string_lossy()).collect();
    let skipped = |name: &str| name == ".lapis-vanilla" || name.ends_with(".lapis-tmp");
    if parts.iter().any(|name| skipped(name)) {
        return None;
    }
    Some(parts.join("/"))
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
