//! Conflicts, devices, save nodes and pending actions as hosts see them
//! (`protocol/v1/lapis-sync.md` §5.1).

use chrono::{DateTime, Utc};
use lapis_domain::{Dataset, LaunchAction};
use lapis_store::PendingReason;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Whose state a side of a conflict is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictSideKind {
    /// This device's head.
    Local,
    /// Another device's head.
    Remote,
}

/// One head of a conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSide {
    pub side: ConflictSideKind,
    pub save_id: String,
    pub device_id: String,
    pub device_name: Option<String>,
    pub saved_at: DateTime<Utc>,
    pub size_bytes: u64,
    /// That device's playtime for the game when it saved.
    pub playtime_seconds: Option<u64>,
}

/// A conflict between devices' histories. Named apart from the registry's `ConflictDto`; the
/// wire shape is the specification's `ConflictDto`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictDto {
    pub id: String,
    pub dataset: Dataset,
    pub game_id: Uuid,
    pub detected_at: DateTime<Utc>,
    pub sides: Vec<ConflictSide>,
}

/// How `resolve_conflict` settles a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictChoice {
    /// Keep this device's saves; the other heads become ancestors.
    KeepLocal,
    /// Take the newest other head's saves.
    KeepRemote,
    /// Keep this device's saves and label the other heads so they can be restored.
    KeepBoth,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveResult {
    /// The merge node that joins the heads.
    pub save_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDto {
    pub device_id: String,
    pub name: String,
    pub os: String,
    pub is_this_device: bool,
    /// The wall time of the newest op held here from it.
    pub last_seen_at: Option<DateTime<Utc>>,
    /// What it last wrote in its own record.
    pub last_sync_at: Option<DateTime<Utc>>,
    /// The instances its ops came through.
    pub via: Vec<String>,
}

/// A node of a game's save history, from any device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveNodeDto {
    pub save_id: String,
    pub parents: Vec<String>,
    pub device_id: String,
    pub device_name: Option<String>,
    pub saved_at: DateTime<Utc>,
    pub label: Option<String>,
    pub reason: Option<String>,
    pub size_bytes: u64,
    pub playtime_seconds: Option<u64>,
    /// Part of an open conflict.
    pub conflict: bool,
    /// Some device's current head.
    pub is_head: bool,
    pub head_of: Vec<String>,
    /// The manifest and every file are here.
    pub blobs_local: bool,
}

/// Why an action waits for the player's word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PendingActionReason {
    /// This device never had it.
    New,
    /// Another device changed an action this device had accepted.
    Changed,
}

impl From<PendingReason> for PendingActionReason {
    fn from(reason: PendingReason) -> Self {
        match reason {
            PendingReason::New => Self::New,
            PendingReason::Changed => Self::Changed,
        }
    }
}

/// A launch action that came from another device and is not accepted here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingActionDto {
    pub action_id: String,
    pub action: LaunchAction,
    pub from_device_id: Option<String>,
    pub from_device_name: Option<String>,
    pub reason: PendingActionReason,
}
