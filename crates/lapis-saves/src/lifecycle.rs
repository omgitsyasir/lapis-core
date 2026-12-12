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

use crate::{Result, SaveLocation, Snapshot, SnapshotStore, capture};

/// Who holds the states recorded here.
const PROVIDER: &str = "local";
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
    /// interrupted restore first.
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
            Some(head) if head.save_id == fingerprint => LaunchChange::Unchanged,
            Some(head) => {
                let note = Some("changed outside Lapis");
                self.record(&fingerprint, Some(head.save_id), saved_at, now, note)?;
                LaunchChange::ChangedOutside
            }
        };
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
        let parent = before.map(str::to_owned);
        self.record(&fingerprint, parent, saved_at, now, None)?;
        Ok(Some(fingerprint))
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
        let size = |s: Snapshot| s.files.iter().fold(0, |t, f| f.size.saturating_add(t));
        self.store.append_save(&SaveLineageEntry {
            game_id: self.game_id,
            provider: PROVIDER.to_owned(),
            save_id: save_id.to_owned(),
            parent_save_id: parent,
            device_id: Some(self.device_id.clone()),
            saved_at,
            recorded_at: now,
            note: note.map(str::to_owned),
            label: None,
            size_bytes: self.snapshots.load(save_id).ok().map(size),
            conflict: note == Some(CONFLICT_COPY),
        })?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
