//! What callers send and what operations answer.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lapis_domain::{
    AchievementProgress, CanonicalId, GameEntity, GameMetadata, GameSource, PrefixTarget,
    TransferJob, TransferKind, TreeHash,
};
use lapis_launch::{Compat, LaunchNotice, LaunchRequest};
use lapis_saves::{LaunchChange, PreLaunch, RestoreReport};
use lapis_store::Enqueued;
use lapis_transfers::TransferRequest;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequestDto {
    pub canonical_id: CanonicalId,
    pub title: String,
    pub source: GameSource,
    pub driver_key: String,
    pub kind: TransferKind,
    pub destination: PathBuf,
    /// Defaults to the source's manifest hash.
    #[serde(default)]
    pub expected_tree_hash: Option<TreeHash>,
    #[serde(default)]
    pub driver_state: Option<String>,
    /// For a record that doesn't exist yet.
    #[serde(default)]
    pub metadata: GameMetadata,
}

impl From<TransferRequestDto> for TransferRequest {
    fn from(dto: TransferRequestDto) -> Self {
        Self {
            canonical_id: dto.canonical_id,
            title: dto.title,
            source: dto.source,
            driver_key: dto.driver_key,
            kind: dto.kind,
            destination: dto.destination,
            expected_tree_hash: dto.expected_tree_hash,
            driver_state: dto.driver_state,
            metadata: dto.metadata,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueResult {
    pub job: TransferJob,
    /// The game already had this job, and nothing was added.
    pub already_active: bool,
}

impl From<Enqueued> for EnqueueResult {
    fn from(enqueued: Enqueued) -> Self {
        let (job, already_active) = match enqueued {
            Enqueued::Created(job) => (job, false),
            Enqueued::AlreadyActive(job) => (job, true),
        };
        Self {
            job,
            already_active,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRequestDto {
    pub game_id: Uuid,
    /// A launch action by id, else by name. If `None`, a game action is chosen for the host.
    #[serde(default)]
    pub action: Option<String>,
    /// A ROM by its path in the game; wins over `action`.
    #[serde(default)]
    pub rom: Option<String>,
    /// The streaming client, which picks the config profile.
    #[serde(default)]
    pub client_id: Option<String>,
    /// How to run a Wine or Proton action.
    #[serde(default)]
    pub compat: Option<CompatDto>,
    #[serde(default)]
    pub extra_args: Vec<String>,
    /// Opaque run attributes the run starts with (`private`: `"true"` marks it private).
    /// Checked before the game is claimed: a bad map is `run.invalidAttribute`.
    /// Since 0.1.0-beta.10.
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
}

/// The Wine or Proton to run a Windows game with.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatDto {
    pub program: String,
    /// Before the game's executable, e.g. Proton's `run`.
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub prefix: PrefixTarget,
}

impl From<LaunchRequestDto> for LaunchRequest {
    fn from(dto: LaunchRequestDto) -> Self {
        Self {
            game_id: dto.game_id,
            action: dto.action,
            rom: dto.rom,
            client_id: dto.client_id,
            compat: dto.compat.map(|c| Compat {
                program: c.program,
                args: c.args,
                env: c.env,
                prefix: c.prefix,
            }),
            extra_args: dto.extra_args,
            attributes: dto.attributes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    /// `None` if the session couldn't be recorded.
    pub session_id: Option<Uuid>,
    pub pid: Option<u32>,
    pub notices: Vec<LaunchNotice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveChange {
    NoSaves,
    FirstSeen,
    Unchanged,
    ChangedOutside,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotResult {
    /// The save id of the saves as they are; `None` when there are none.
    pub fingerprint: Option<String>,
    pub change: SaveChange,
    /// Links among the saves, which are not backed up.
    pub skipped_links: Vec<PathBuf>,
    /// The save id kept while finishing an interrupted restore.
    pub conflict_copy: Option<String>,
}

impl From<PreLaunch> for SnapshotResult {
    fn from(taken: PreLaunch) -> Self {
        Self {
            fingerprint: taken.fingerprint,
            change: match taken.change {
                LaunchChange::NoSaves => SaveChange::NoSaves,
                LaunchChange::FirstSeen => SaveChange::FirstSeen,
                LaunchChange::Unchanged => SaveChange::Unchanged,
                LaunchChange::ChangedOutside => SaveChange::ChangedOutside,
            },
            skipped_links: taken.skipped_links,
            conflict_copy: taken.conflict_copy,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    /// The saves had moved on from this device's last recorded state.
    pub diverged: bool,
    /// The recorded copy of what the restore replaced.
    pub preserved: Option<String>,
}

impl From<RestoreReport> for RestoreResult {
    fn from(report: RestoreReport) -> Self {
        Self {
            diverged: report.diverged,
            preserved: report.preserved,
        }
    }
}

/// What an achievement report came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockResult {
    /// No device had unlocked it until this report.
    pub first_unlock: bool,
    /// Of all devices together.
    #[serde(flatten)]
    pub progress: AchievementProgress,
}

/// How to ask a metadata provider about a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefreshOptions {
    /// The provider's metadata values win over the game's; by default it only fills gaps.
    /// Provider artwork images are refreshed by kind either way.
    pub replace: bool,
    /// BCP 47; `en` when not given.
    pub language: Option<String>,
}

/// What a metadata refresh came to.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshResult {
    pub game: GameEntity,
    /// The id of the extension that was asked.
    pub provider: String,
    /// What it sent and was not written: `actions`, `savePaths` or `savePaths:<path>`.
    pub skipped: Vec<String>,
}
