//! One error type with stable codes, whatever failed underneath.

use std::path::PathBuf;

use lapis_domain::{CoreError, GameState};
use lapis_extensions::ExtensionError;
use lapis_fs::FsError;
use lapis_launch::{LaunchError, LaunchFailure, LaunchNotice};
use lapis_saves::SavesError;
use lapis_store::StoreError;
use lapis_transfers::ManagerError;
use serde::Serialize;
use uuid::Uuid;

use crate::fs_codes::fs_code;

pub type Result<T, E = EngineError> = std::result::Result<T, E>;

const INTERNAL: &str = "internal";
const SHUTTING_DOWN: &str = "engine.shuttingDown";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize)]
#[error("{message}")]
pub struct EngineError {
    /// Stable and machine-readable, like `game.running`.
    pub code: &'static str,
    /// For people; its wording may change.
    pub message: String,
    /// What a failed launch had noticed up to then.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<LaunchNotice>,
}

impl EngineError {
    fn new(code: &'static str, error: impl ToString) -> Self {
        Self {
            code,
            message: error.to_string(),
            notices: Vec::new(),
        }
    }

    pub(crate) fn shutting_down() -> Self {
        Self::new(SHUTTING_DOWN, "the engine is shutting down")
    }
}

/// What a library call refuses.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LibraryError {
    #[error("launch action '{name}' can't be used: {reason}")]
    InvalidAction { name: String, reason: &'static str },

    #[error("the DLC list can't be used: {0}")]
    InvalidDlc(&'static str),

    #[error("save path '{0}' is empty, contains '..' or has a bad include or store")]
    InvalidSavePath(String),

    #[error("the store identity can't be used: {0}")]
    InvalidIdentity(&'static str),

    #[error("a UTC offset of {0} minutes is a day or more")]
    InvalidOffset(i32),

    #[error("a save label has at most 200 characters")]
    InvalidLabel,

    #[error("'{}' can't be a game's folder: {reason}", path.display())]
    InvalidInstallDir { path: PathBuf, reason: &'static str },

    #[error("artwork {} can't be used: {reason}", path.as_ref().map_or_else(
        || "entry".to_owned(),
        |p| format!("file '{}'", p.display()),
    ))]
    InvalidSource {
        path: Option<PathBuf>,
        reason: &'static str,
    },

    #[error("the logo position needs percentages above 0 and at most 100")]
    InvalidLogoPosition,

    #[error("too much artwork: {0}")]
    TooLarge(String),

    #[error("'{}' is not a supported image or video type", .0.display())]
    UnsupportedType(PathBuf),

    #[error("the overlay binding can't be used: {0}")]
    InvalidBinding(String),

    #[error("game {0} has an unfinished save restore")]
    RestorePending(Uuid),

    #[error(transparent)]
    Fs(#[from] FsError),
}

fn library_code(error: &LibraryError) -> &'static str {
    match error {
        LibraryError::InvalidAction { .. } => "library.invalidAction",
        LibraryError::InvalidDlc(_) => "library.invalidDlc",
        LibraryError::InvalidBinding(_) => "overlay.invalidBinding",
        LibraryError::InvalidSavePath(_) => "library.invalidSavePath",
        LibraryError::InvalidIdentity(_) => "saves.invalidIdentity",
        LibraryError::InvalidLabel => "saves.invalidLabel",
        LibraryError::InvalidOffset(_) => "playtime.invalidOffset",
        LibraryError::InvalidInstallDir { .. } => "game.invalidInstallDir",
        LibraryError::InvalidSource { .. } | LibraryError::InvalidLogoPosition => {
            "media.invalidSource"
        }
        LibraryError::TooLarge(_) => "media.tooLarge",
        LibraryError::UnsupportedType(_) => "media.unsupportedType",
        LibraryError::RestorePending(_) => "saves.restorePending",
        LibraryError::Fs(_) => INTERNAL,
    }
}

fn domain_code(error: &CoreError) -> &'static str {
    match error {
        CoreError::InvalidStateTransition {
            from: GameState::Running | GameState::Suspended,
            ..
        } => "game.running",
        CoreError::InvalidStateTransition { .. } => "game.invalidState",
        CoreError::InvalidTransferTransition { .. } => "transfer.invalidState",
        CoreError::InvalidCanonicalId(_) => "game.invalidId",
        CoreError::InvalidManifest(_) => "extension.invalidManifest",
    }
}

fn store_code(error: &StoreError) -> &'static str {
    match error {
        StoreError::AlreadyLocked(_) => "engine.alreadyRunning",
        StoreError::AlreadyRunning(_) => "game.running",
        StoreError::Domain(error) => domain_code(error),
        StoreError::NotFound { entity, .. } => match *entity {
            "game" | "game of transfer" => "game.notFound",
            "transfer" => "transfer.notFound",
            "save" => "saves.snapshotMissing",
            _ => "store.notFound",
        },
        StoreError::UnsupportedSchema { .. } => "store.unsupportedSchema",
        StoreError::DestinationTaken(_) => "transfer.destinationTaken",
        StoreError::InstallElsewhere(_) => "transfer.installElsewhere",
        StoreError::NotResumable(_) => "transfer.notResumable",
        StoreError::TransferActive(_) => "transfer.active",
        StoreError::GameExists(_) => "game.exists",
        StoreError::InstallDirTaken(_) => "game.installDirTaken",
        StoreError::InstallAdopted(_) => "transfer.adoptedInstall",
        StoreError::Sqlite(_)
        | StoreError::Json(_)
        | StoreError::Corrupt { .. }
        | StoreError::Io(_) => INTERNAL,
    }
}

fn saves_code(error: &SavesError) -> &'static str {
    match error {
        SavesError::Store(error) => store_code(error),
        SavesError::MissingSnapshot(_) => "saves.snapshotMissing",
        SavesError::CorruptSnapshot(_) | SavesError::CorruptBlob(_) => "saves.snapshotDamaged",
        SavesError::UnresolvedRule(_) => "saves.unresolvedRule",
        SavesError::PrefixRequired | SavesError::PrefixNotFound(_) => "saves.prefixMissing",
        SavesError::SaveChanged(_) => "saves.changed",
        SavesError::SymlinkInPath(_) | SavesError::TargetIsDirectory(_) => "saves.blocked",
        SavesError::SessionActive | SavesError::LiveFileInUse { .. } => "saves.configInUse",
        SavesError::InvalidProfilePath { .. } | SavesError::DuplicateLivePath(_) => {
            "saves.invalidProfile"
        }
        SavesError::Fs(_)
        | SavesError::Io { .. }
        | SavesError::Json { .. }
        | SavesError::NoHome
        | SavesError::NonUtf8Name(_)
        | SavesError::RecoveryFailed { .. } => INTERNAL,
    }
}

fn launch_code(error: &LaunchError) -> &'static str {
    match error {
        LaunchError::Store(error) => store_code(error),
        LaunchError::Saves(error) => saves_code(error),
        LaunchError::Io(_) => "launch.startFailed",
        LaunchError::AlreadyRunning(_) | LaunchError::Watched(_) => "game.running",
        LaunchError::NotRunning(_) => "game.notRunning",
        LaunchError::ForgetFailed { .. } => "game.forgetFailed",
        LaunchError::StillStarting(_) => "game.stillStarting",
        LaunchError::StopFailed { .. } => "game.stopFailed",
        LaunchError::SuspendUnsupported { .. } => "game.suspendUnsupported",
        LaunchError::SuspendFailed { .. } => "game.suspendFailed",
        LaunchError::ShuttingDown => SHUTTING_DOWN,
        LaunchError::NotInstalled(_) => "game.notInstalled",
        LaunchError::UnknownAction(_) => "launch.unknownAction",
        LaunchError::UnknownRom(_) => "launch.unknownRom",
        LaunchError::DlcRequired { .. } => "launch.dlcRequired",
        LaunchError::NothingToRun => "launch.nothingToRun",
        LaunchError::NoEmulator(_) => "launch.noEmulator",
        LaunchError::RunnerRequired => "launch.runnerRequired",
        LaunchError::InvalidPath { .. } => "launch.invalidPath",
        LaunchError::ScriptFailed { .. } => "launch.scriptFailed",
        LaunchError::ScriptTimedOut { .. } => "launch.scriptTimedOut",
        LaunchError::Overlay { code, .. } => code,
        LaunchError::Fs(error) => fs_code(error),
        LaunchError::Join(_) | LaunchError::Interrupted => INTERNAL,
    }
}

impl From<LibraryError> for EngineError {
    fn from(error: LibraryError) -> Self {
        Self::new(library_code(&error), error)
    }
}

impl From<StoreError> for EngineError {
    fn from(error: StoreError) -> Self {
        Self::new(store_code(&error), error)
    }
}

impl From<SavesError> for EngineError {
    fn from(error: SavesError) -> Self {
        Self::new(saves_code(&error), error)
    }
}

impl From<LaunchError> for EngineError {
    fn from(error: LaunchError) -> Self {
        Self::new(launch_code(&error), error)
    }
}

impl From<LaunchFailure> for EngineError {
    fn from(failure: LaunchFailure) -> Self {
        Self {
            notices: failure.notices,
            ..failure.error.into()
        }
    }
}

impl From<ManagerError> for EngineError {
    fn from(error: ManagerError) -> Self {
        let code = match &error {
            ManagerError::Store(error) => store_code(error),
            ManagerError::Domain(error) => domain_code(error),
            ManagerError::UnknownProvider(_) => "transfer.unknownProvider",
            ManagerError::InvalidDestination { .. } => "transfer.invalidDestination",
            ManagerError::NotFound(_) => "transfer.notFound",
            ManagerError::NotPausable(_) => "transfer.notPausable",
            ManagerError::TooLateToCancel(_) => "transfer.tooLateToCancel",
            ManagerError::HalfApplied(_) => "transfer.halfApplied",
            ManagerError::ShuttingDown => SHUTTING_DOWN,
            ManagerError::Fs(_) | ManagerError::Io { .. } | ManagerError::Task(_) => INTERNAL,
        };
        Self::new(code, error)
    }
}

impl From<ExtensionError> for EngineError {
    fn from(error: ExtensionError) -> Self {
        let code = match &error {
            ExtensionError::Store(error) => store_code(error),
            ExtensionError::NotFound(_) => "extension.notFound",
            ExtensionError::NotUsable { .. } => "extension.notUsable",
            ExtensionError::Disabled(_) => "extension.disabled",
            ExtensionError::NotExecutable(_) => "extension.notExecutable",
            ExtensionError::NotAnOverlay(_) => "extension.notOverlay",
            ExtensionError::NotRunnable(_) => "extension.notRunnable",
            ExtensionError::InvalidPublisherKey => "extension.invalidPublisherKey",
            ExtensionError::NothingToReplace(_) => "extension.nothingToReplace",
            ExtensionError::SourceChanged(_) => "extension.sourceChanged",
            ExtensionError::Fs(error) => fs_code(error),
            ExtensionError::Io(_) => INTERNAL,
        };
        Self::new(code, error)
    }
}

impl From<tokio::task::JoinError> for EngineError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::new(INTERNAL, error)
    }
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod tests;
