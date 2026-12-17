//! What the sync calls report: status, applied batches and passes
//! (`protocol/v1/lapis-sync.md` §5.1).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lapis_domain::Dataset;
use serde::{Deserialize, Serialize};

use crate::remote_dto::RemoteDto;

/// The state of the sync engine as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncStatusState {
    /// No instance is registered, so nothing syncs.
    Disabled,
    Idle,
    Syncing,
    /// The last pass could not reach an instance.
    Offline,
    /// The last pass failed.
    Error,
}

/// How a pass for one instance stands, as events and pass reports tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncEventState {
    Syncing,
    Synced,
    Idle,
    Offline,
    Error,
    AuthRequired,
    Locked,
    /// The pass ran while part of the remote was down.
    Degraded,
}

/// Why a pass stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEventError {
    /// Stable; the remote's own code, such as `remote.offline`, is kept unchanged.
    pub code: String,
    /// For people.
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusDto {
    pub state: SyncStatusState,
    pub device_id: String,
    /// The hybrid logical clock, as written in ops.
    pub clock: String,
    /// Ops not yet pushed to every instance that carries their dataset.
    pub pending_ops: u32,
    /// When a pass last succeeded, for the instance that did so most recently.
    pub last_sync_at: Option<DateTime<Utc>>,
    /// Open save conflicts.
    pub conflicts: u32,
    /// Blobs this device wants and does not have.
    pub missing_blobs: u32,
    /// For every dataset: whether its first full pull has finished on this device. A device
    /// that upgraded starts with all false. Since 0.1.0-beta.11.
    pub initial_pull_done: BTreeMap<Dataset, bool>,
    /// Every sync instance, with its status.
    pub remotes: Vec<RemoteDto>,
}

/// What `apply_changes` did with a batch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    /// Ops newly applied.
    pub applied: u32,
    /// Ops that were held already.
    pub duplicates: u32,
    /// Ops kept but not applied: a newer schema, an unknown kind, waiting for ancestry, or
    /// never applicable here.
    pub deferred: u32,
    /// Ids of the save conflicts the batch created.
    pub conflicts: Vec<String>,
    pub missing_blobs: u32,
}

/// What one pass did for one instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePassReport {
    pub remote_id: String,
    pub state: SyncEventState,
    /// Ops received.
    pub pulled: u32,
    /// Ops sent.
    pub pushed: u32,
    /// Received ops that were applied.
    pub applied: u32,
    /// Ids of the save conflicts the pass created.
    pub conflicts: Vec<String>,
    pub missing_blobs: u32,
    /// Set when the pass stopped early.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<SyncEventError>,
}

impl RemotePassReport {
    pub(crate) fn new(remote_id: &str) -> Self {
        Self {
            remote_id: remote_id.to_owned(),
            state: SyncEventState::Synced,
            pulled: 0,
            pushed: 0,
            applied: 0,
            conflicts: Vec::new(),
            missing_blobs: 0,
            error: None,
        }
    }
}

/// What `sync_now` did: one report for each instance it ran a pass for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPassReport {
    pub remotes: Vec<RemotePassReport>,
}
