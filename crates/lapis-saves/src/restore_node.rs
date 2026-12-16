//! Restoring, or recording, a state that belongs to the shared save history rather than to
//! this device alone (`protocol/v1/lapis-sync.md` §3.6): following another device's node, or
//! a merge node that joins diverged heads.

use chrono::{DateTime, Utc};

use crate::snapshot::capture;
use crate::{RestoreReport, Result, SaveSession};

/// How a restored or kept state enters the node graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeTarget {
    /// The state is `node`, a node of another device's history: this device's head moves to
    /// it and no node is created.
    Adopt { node: String, manifest: String },
    /// The state joins `parents` in a new node; `labels` name other nodes.
    Merge {
        parents: Vec<String>,
        manifest: String,
        labels: Vec<(String, String)>,
    },
}

impl SaveSession<'_> {
    /// [`restore`](Self::restore) of the imported snapshot `save_id`, recorded as `target`.
    pub fn restore_node(
        &self,
        save_id: &str,
        target: NodeTarget,
        now: DateTime<Utc>,
    ) -> Result<RestoreReport> {
        self.restore_as(save_id, Some(&target), now)
    }

    /// Records the saves as they are as a merge node, writing no files: the player kept
    /// this device's state over the other heads. `target` must be a `Merge`; the manifest
    /// is the one of the state that is kept.
    pub fn record_merge(
        &self,
        target: NodeTarget,
        saved_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let manifest = match &target {
            NodeTarget::Merge { manifest, .. } | NodeTarget::Adopt { manifest, .. } => manifest,
        };
        let save_id = self.snapshots.import_manifest(manifest)?;
        let parent = self.head()?.map(|head| head.save_id);
        let note = Some("merged");
        self.record_node(&save_id, parent, saved_at, now, note, &target)
    }

    /// Makes the snapshot of the manifest blob `manifest` known to this game, ready for
    /// [`restore_node`](Self::restore_node); every file blob it names must be local.
    pub fn import_manifest(&self, manifest: &str) -> Result<String> {
        self.snapshots.import_manifest(manifest)
    }

    /// Whether the saves the rules select now are what this device's head holds. With no head
    /// that is the case when the rules select nothing.
    pub fn live_matches_head(&self) -> Result<bool> {
        let captured = capture(&self.locations)?;
        let live = (!captured.snapshot.files.is_empty()).then(|| captured.snapshot.fingerprint());
        Ok(match self.head()? {
            None => live.is_none(),
            Some(head) => self.selected_fingerprint(&head.save_id) == live,
        })
    }

    pub(crate) fn record_node(
        &self,
        save_id: &str,
        parent: Option<String>,
        saved_at: DateTime<Utc>,
        now: DateTime<Utc>,
        note: Option<&str>,
        target: &NodeTarget,
    ) -> Result<()> {
        let (entry, _) = self.lineage_entry(save_id, parent, saved_at, now, note);
        match target {
            NodeTarget::Adopt { node, manifest } => {
                self.store.append_adopted_save(&entry, manifest, node)?;
            }
            NodeTarget::Merge {
                parents,
                manifest,
                labels,
            } => {
                self.store
                    .append_merge_save(&entry, manifest, parents, labels)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "restore_node_tests.rs"]
mod tests;
