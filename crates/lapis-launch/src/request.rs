//! What a caller asks to launch, and what it hears back.

use std::collections::BTreeMap;
use std::fmt;

use lapis_domain::{PrefixTarget, ProcessorRecord, ScriptHookKind};
use serde::{Deserialize, Serialize};

use crate::ProcessorTrigger;
use crate::script_plan::ScriptScope;
use uuid::Uuid;

#[derive(Debug, Clone, Default)]
pub struct LaunchRequest {
    pub game_id: Uuid,
    /// A [`lapis_domain::LaunchAction`] by id, else by name; chosen for the host if `None`.
    pub action: Option<String>,
    /// A ROM by its [`lapis_domain::RomEntry::path`]; wins over `action`.
    pub rom: Option<String>,
    /// The streaming client, which picks the config profile.
    pub client_id: Option<String>,
    /// How to run a Wine or Proton action.
    pub compat: Option<Compat>,
    pub extra_args: Vec<String>,
    /// Opaque attributes the run starts with; checked before the game is claimed.
    pub attributes: BTreeMap<String, String>,
}

/// The Wine or Proton to run a Windows game with.
#[derive(Debug, Clone)]
pub struct Compat {
    pub program: String,
    /// Before the game's executable, e.g. Proton's `run`.
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub prefix: PrefixTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Hook {
    PreLaunch,
    PostLaunch,
    PostExit,
}

impl Hook {
    /// The name scripts see in `LAPIS_HOOK`, and the one in file names.
    pub fn env_name(self) -> &'static str {
        match self {
            Self::PreLaunch => "preLaunch",
            Self::PostLaunch => "postLaunch",
            Self::PostExit => "postExit",
        }
    }
}

impl From<Hook> for ScriptHookKind {
    fn from(hook: Hook) -> Self {
        match hook {
            Hook::PreLaunch => Self::PreLaunch,
            Hook::PostLaunch => Self::PostLaunch,
            Hook::PostExit => Self::PostExit,
        }
    }
}

impl fmt::Display for Hook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PreLaunch => "pre-launch",
            Self::PostLaunch => "post-launch",
            Self::PostExit => "post-exit",
        })
    }
}

/// Something the player may want to know that didn't stop the launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LaunchNotice {
    /// An interrupted restore was finished; the changes it overwrote are kept as `save_id`.
    ConflictCopy { save_id: String },
    /// The saves changed while Lapis wasn't watching.
    ChangedOutside,
    /// Links among the saves are not backed up.
    SkippedLinks,
    /// Some save paths can't be used on this device.
    SkippedSaveRules,
    /// Another game's config session is unreadable.
    SkippedConfigSession { game_id: Uuid, reason: String },
    /// The game is protected, so its overlay was removed.
    OverlayRemoved,
    /// The first run creates the prefix; saves and profile wait until then.
    PrefixNotInitialised,
    /// Playtime may be lost, and a restart won't know the game is running.
    SessionNotRecorded,
    /// A script failed or ran too long.
    ScriptFailed {
        hook: Hook,
        scope: ScriptScope,
        /// `script.failed` or `script.timedOut`.
        code: String,
        exit_code: Option<i32>,
        timed_out: bool,
        reason: String,
        /// The last bytes the script wrote to standard error.
        stderr_tail: String,
    },
    /// Scripts are set up but switched off: scripts skipped: disabled.
    ScriptsSkipped,
    /// The game runs with its original executable: the processed one wasn't mounted, or
    /// the processor failed.
    ProcessorSkipped {
        /// `processor.failed`, `processor.protected`, `processor.pathOwned` or
        /// `processor.mountFailed`.
        code: String,
        reason: String,
    },
    /// An overlay pack's `prepare` failed, but the pack sets `prepareOptional`: it went
    /// on without the files `prepare` makes.
    OverlayPrepareSkipped {
        extension_id: String,
        /// `overlay.prepareFailed` or `overlay.prepareTooLarge`.
        code: String,
        reason: String,
    },
}

/// How a run ended and what was done after it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitSummary {
    pub exit_code: Option<i32>,
    pub played_seconds: u64,
    /// The saves the run left, if they changed.
    pub save_id: Option<String>,
    pub notices: Vec<LaunchNotice>,
    /// Steps after the game that failed; the others still ran.
    pub errors: Vec<String>,
    /// The launcher shut down while the game was still running, so nothing after the game
    /// has been done yet.
    pub detached: bool,
}

/// What [`crate::GameLauncher::subscribe`] reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LaunchEvent {
    Started {
        game_id: Uuid,
        session_id: Option<Uuid>,
        pid: Option<u32>,
    },
    /// The game ended and the clean-up after it is done.
    Exited { game_id: Uuid, summary: ExitSummary },
    /// The attributes of a run really changed; `attributes` is the whole map. Never sent for a
    /// change that alters nothing, and in the order the changes were made.
    RunAttributesChanged {
        game_id: Uuid,
        run_id: Uuid,
        attributes: BTreeMap<String, String>,
    },
    /// The game's processes are frozen.
    Suspended { game_id: Uuid },
    /// A suspended game runs again.
    Resumed { game_id: Uuid },
    /// A game the player declared over: its process, if any, was left alone.
    Forgotten { game_id: Uuid },
    /// The program that runs beside the game couldn't be started. The game is unaffected.
    CompanionFailed { game_id: Uuid, reason: String },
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
}
