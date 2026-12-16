use std::io;
use std::path::PathBuf;

use lapis_domain::CanonicalId;
use lapis_fs::FsError;
use lapis_saves::SavesError;
use lapis_store::StoreError;
use uuid::Uuid;

use crate::{Hook, LaunchNotice, ScriptReport};

pub type Result<T, E = LaunchError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error(transparent)]
    Store(#[from] StoreError),

    #[error(transparent)]
    Saves(#[from] SavesError),

    #[error(transparent)]
    Fs(#[from] FsError),

    #[error("overlay {extension_id}: {message}")]
    Overlay {
        extension_id: String,
        /// The applier's [`OverlayRefusal`](crate::OverlayRefusal) code.
        code: &'static str,
        message: String,
    },

    #[error("could not start the process: {0}")]
    Io(#[from] io::Error),

    #[error("background work failed: {0}")]
    Join(#[from] tokio::task::JoinError),

    #[error("the launch task stopped before the game started")]
    Interrupted,

    #[error("game {0} is already running")]
    AlreadyRunning(Uuid),

    #[error("game {0} is not running")]
    NotRunning(Uuid),

    #[error("game {0} is being watched by this launcher: stop it instead")]
    Watched(Uuid),

    #[error("could not forget the run of game {game_id}: {reason}")]
    ForgetFailed { game_id: Uuid, reason: String },

    #[error("game {0} is still starting")]
    StillStarting(Uuid),

    #[error("could not stop game {game_id}: {reason}")]
    StopFailed { game_id: Uuid, reason: String },

    #[error("game {game_id} can't be suspended: {reason}")]
    SuspendUnsupported { game_id: Uuid, reason: String },

    #[error("could not suspend or resume game {game_id}: {reason}")]
    SuspendFailed { game_id: Uuid, reason: String },

    /// Run attributes that break the rules; the message holds no key or value.
    #[error(transparent)]
    InvalidAttributes(#[from] lapis_domain::InvalidRunAttributes),

    #[error("the launcher is shutting down")]
    ShuttingDown,

    #[error("game {0} is not installed and ready")]
    NotInstalled(Uuid),

    #[error("the game has no action '{0}' for this device")]
    UnknownAction(String),

    /// The action came from another device and has not been accepted here.
    #[error("action '{0}' is waiting to be accepted on this device")]
    ActionPending(String),

    #[error("'{action}' needs the DLC {dlc}")]
    DlcRequired { action: String, dlc: CanonicalId },

    #[error("the game has no ROM '{0}'")]
    UnknownRom(String),

    #[error("the game has nothing to run")]
    NothingToRun,

    #[error("no emulator is set up for '{0}'")]
    NoEmulator(String),

    /// An uninstall that was refused or could not be completed.
    #[error("{message}")]
    Uninstall { code: &'static str, message: String },

    /// A rerun for a game with no processor tool chosen.
    #[error("game {0} has no executable processor set up")]
    ProcessorNotConfigured(Uuid),

    #[error("a Windows game needs Wine or Proton here")]
    RunnerRequired,

    #[error("invalid path '{}': {reason}", path.display())]
    InvalidPath { path: PathBuf, reason: String },

    #[error("the {hook} script failed: {reason}")]
    ScriptFailed {
        hook: Hook,
        reason: String,
        report: Box<ScriptReport>,
    },

    #[error("the {hook} script ran longer than {seconds} s")]
    ScriptTimedOut {
        hook: Hook,
        seconds: u64,
        report: Box<ScriptReport>,
    },
}

/// Why a launch didn't happen, with what had been noticed up to then.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct LaunchFailure {
    pub error: LaunchError,
    pub notices: Vec<LaunchNotice>,
}
