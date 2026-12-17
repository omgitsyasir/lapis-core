//! What [`crate::LapisEngine::subscribe`] reports.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lapis_domain::{Dataset, Diagnostic, GameState, ProcessorRecord, TransferJob, UserId};
use lapis_extensions::DaemonState;
use lapis_launch::{ExitSummary, LaunchNotice, ProcessorTrigger};
use serde::Serialize;
use serde_json::Number;
use uuid::Uuid;

use crate::storage_dto::StorageUsage;
use crate::sync_dto::{SyncEventError, SyncEventState};
use crate::user_identity::IdentityStateKind;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
// A job is what nearly every event carries.
#[allow(clippy::large_enum_variant)]
pub enum EngineEvent {
    TransferChanged {
        job: TransferJob,
    },
    TransferRemoved {
        id: Uuid,
    },
    GameStarted {
        game_id: Uuid,
        session_id: Option<Uuid>,
        pid: Option<u32>,
    },
    /// The game ended and the clean-up after it is done.
    GameExited {
        game_id: Uuid,
        summary: ExitSummary,
    },
    /// The attributes of a run really changed. `attributes` is the whole map, and `run_id`
    /// names the run, which an engine restart does not change. Never sent for a change that
    /// alters nothing; sent in the order the changes were made. Since 0.1.0-beta.10.
    RunAttributesChanged {
        game_id: Uuid,
        run_id: Uuid,
        attributes: BTreeMap<String, String>,
    },
    /// The game's processes are frozen.
    GameSuspended {
        game_id: Uuid,
    },
    /// A suspended game runs again.
    GameResumed {
        game_id: Uuid,
    },
    GameStateChanged {
        game_id: Uuid,
        /// `None` once the record is gone.
        state: Option<GameState>,
    },
    SaveConflict {
        game_id: Uuid,
        reason: ConflictReason,
        /// The kept or newly recorded save, when there is one to name.
        save_id: Option<String>,
    },
    /// A call added or edited this game, so read it again.
    GameChanged {
        game_id: Uuid,
    },
    /// Sent only the first time, whichever device reports it later.
    AchievementUnlocked {
        game_id: Uuid,
        api_name: String,
        unlocked_at: DateTime<Utc>,
        /// `file:<format>` when read from an achievement file; omitted for calls and IPC.
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// What a game says its player is doing; at most one a second for each, and not kept.
    RichPresence {
        game_id: Uuid,
        platform: String,
        status: Option<String>,
        fields: BTreeMap<String, String>,
    },
    /// A running game reported stats (IPC `statsUpdated`); they are stored, newest value per
    /// name. At most one a second for each run.
    StatsUpdated {
        game_id: Uuid,
        platform: String,
        stats: BTreeMap<String, Number>,
    },
    /// The executable processor started on the game's executable.
    ProcessorStarted {
        game_id: Uuid,
        tool_id: String,
        trigger: ProcessorTrigger,
    },
    /// The executable processor finished; `record` is what it stored.
    ProcessorFinished {
        game_id: Uuid,
        record: ProcessorRecord,
    },
    /// A sync pass for one instance started, ended or could not run. `game_ids` and
    /// `datasets` say what it covers when that is less than everything.
    SyncStateChanged {
        state: SyncEventState,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        game_ids: Option<Vec<Uuid>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        datasets: Option<Vec<Dataset>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<SyncEventError>,
    },
    /// Two devices' save histories diverged.
    ConflictDetected {
        conflict_id: String,
        dataset: Dataset,
        game_id: Uuid,
    },
    /// A save conflict no longer exists: it was resolved here or on another device.
    ConflictResolved {
        conflict_id: String,
        game_id: Uuid,
        /// The node that joins the histories.
        save_id: String,
        by_device_id: String,
    },
    /// A device was added, renamed or forgotten.
    DevicesChanged,
    /// Blobs of a save node are being fetched; at most four events a second for each fetch.
    SaveFetchProgress {
        game_id: Uuid,
        save_id: String,
        bytes_done: u64,
        bytes_total: u64,
    },
    ExtensionsChanged,
    /// A sync instance was added, changed, removed or reported another status.
    RemotesChanged,
    /// The long-lived process of an extension changed state; `restarts` counts the starts
    /// after the first. `message` says why for `backoff` and `failed`.
    ExtensionProcessChanged {
        id: String,
        state: DaemonState,
        restarts: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// A notification of an extension's process that the engine does not handle itself.
    ExtensionNotification {
        id: String,
        method: String,
        params: serde_json::Value,
    },
    /// An extension's config was replaced here, or a merged op changed it (its process then
    /// starts over); `id` is its recorded id.
    ExtensionConfigChanged {
        id: String,
    },
    /// The settings of a game for an extension changed here or by a merged op;
    /// `extension_id` is the recorded id when the extension is installed.
    GameExtensionSettingsChanged {
        game_id: Uuid,
        extension_id: String,
    },
    /// The settings of a host changed here or by a merged op.
    HostSettingsChanged {
        host: String,
    },
    /// A storage walk finished; `usage` is its result. Since 0.1.0-beta.10.
    StorageUsageChanged {
        usage: StorageUsage,
    },
    ConnectivityChanged,
    /// This device has a user identity now, or lost it (another device revoked it). Since
    /// 0.1.0-beta.11.
    IdentityChanged {
        state: IdentityStateKind,
    },
    /// A device asked to join the user's identity. Since 0.1.0-beta.11.
    JoinRequested {
        request_id: String,
        device_id: String,
        name: String,
        os: String,
    },
    /// A device's certificate was revoked, here or by a merged op. Since 0.1.0-beta.11.
    DeviceRevoked {
        device_id: String,
    },
    /// Documents of a friend arrived: `kinds` names them (`profile`, `presence`, `stats`,
    /// `revokedTokens`, `avatar`). Read them with `friend_documents`. Since 0.1.0-beta.11.
    FriendDocumentsChanged {
        user_id: UserId,
        kinds: Vec<String>,
    },
    /// A friend published a key rotation: their old UserID names a new key, and nothing
    /// changes until it is accepted. Since 0.1.0-beta.11.
    IdentityRotationSeen {
        old_user_id: UserId,
        new_user_id: UserId,
    },
    /// A friend's rotation was accepted: the friend is now known by `new_user_id`. Since
    /// 0.1.0-beta.11.
    FriendRotated {
        old_user_id: UserId,
        new_user_id: UserId,
    },
    /// The first full pull of a dataset finished on this device; sent once ever for each.
    /// Since 0.1.0-beta.11.
    InitialSyncComplete {
        dataset: Dataset,
    },
    /// An entry was added to the log.
    Diagnostic {
        diagnostic: Diagnostic,
    },
    /// Events were lost, so read again whatever is on screen.
    Resync,
    /// Always the last event.
    ShutDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictReason {
    /// Changes an interrupted restore would have overwritten were kept.
    ConflictCopy,
    /// The saves changed while Lapis wasn't watching.
    ChangedOutside,
    /// A restore replaced saves that had moved on.
    Diverged,
}

impl EngineEvent {
    pub(crate) fn conflict(game_id: Uuid, reason: ConflictReason, save_id: Option<String>) -> Self {
        Self::SaveConflict {
            game_id,
            reason,
            save_id,
        }
    }

    /// The save conflicts among a launch's notices.
    pub(crate) fn conflicts_in(
        game_id: Uuid,
        notices: &[LaunchNotice],
    ) -> impl Iterator<Item = Self> {
        notices.iter().filter_map(move |notice| match notice {
            LaunchNotice::ConflictCopy { save_id } => Some(Self::conflict(
                game_id,
                ConflictReason::ConflictCopy,
                Some(save_id.clone()),
            )),
            LaunchNotice::ChangedOutside => Some(Self::conflict(
                game_id,
                ConflictReason::ChangedOutside,
                None,
            )),
            _ => None,
        })
    }
}
