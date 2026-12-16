//! One error type with stable codes, whatever failed underneath.

use lapis_domain::{CoreError, GameState};
use lapis_extensions::ExtensionError;
#[cfg(test)]
use lapis_fs::FsError;
use lapis_launch::{LaunchError, LaunchFailure, LaunchNotice};
use lapis_saves::SavesError;
use lapis_store::StoreError;
use lapis_transfers::ManagerError;
use serde::Serialize;
use serde_json::Value;

use crate::fs_codes::fs_code;
use crate::library_error::library_code;
use crate::sync_codes::saves_data;

pub(crate) use crate::library_error::LibraryError;

pub type Result<T, E = EngineError> = std::result::Result<T, E>;

pub(crate) const INTERNAL: &str = "internal";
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
    /// Machine-readable detail of some codes, like `{"retryable": false}` of
    /// `sync.blobMissing`; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl EngineError {
    pub(crate) fn new(code: &'static str, error: impl ToString) -> Self {
        Self {
            code,
            message: error.to_string(),
            notices: Vec::new(),
            data: None,
        }
    }

    pub(crate) fn with_data(mut self, data: Option<Value>) -> Self {
        self.data = data;
        self
    }

    pub(crate) fn shutting_down() -> Self {
        Self::new(SHUTTING_DOWN, "the engine is shutting down")
    }

    /// For a failure that is reported inside a result.
    pub(crate) fn of_extension(error: &ExtensionError) -> Self {
        Self::new(extension_code(error), error)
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
        CoreError::UnsupportedKind(_) => "extension.unsupportedKind",
        CoreError::InvalidLanguageTag(_) => "engine.invalidLanguageTag",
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
            "save" | "save node" => "saves.snapshotMissing",
            "alias" => "sync.notAnAlias",
            "pending action" => "sync.actionNotPending",
            _ => "store.notFound",
        },
        StoreError::UnsupportedSchema { .. } => "store.unsupportedSchema",
        StoreError::DestinationTaken(_) => "transfer.destinationTaken",
        StoreError::InstallElsewhere(_) => "transfer.installElsewhere",
        StoreError::NotResumable(_) => "transfer.notResumable",
        StoreError::TransferActive(_) => "transfer.active",
        StoreError::GameExists(_) => "game.exists",
        StoreError::CanonicalIdInUse { .. } => "game.idInUse",
        StoreError::InstallDirTaken(_) => "game.installDirTaken",
        StoreError::InstallAdopted(_) => "transfer.adoptedInstall",
        StoreError::Busy(_) => "game.busy",
        StoreError::HalfApplied(_) => "transfer.halfApplied",
        StoreError::TooManyStats { .. } => "ipc.tooManyStats",
        StoreError::Sqlite(_)
        | StoreError::Json(_)
        | StoreError::Corrupt { .. }
        | StoreError::Hlc(_)
        | StoreError::Op(_)
        | StoreError::InvalidBlob(_)
        | StoreError::Io(_) => INTERNAL,
        StoreError::ThisDevice => "sync.thisDevice",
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
        SavesError::MissingBlob(_) => "sync.blobMissing",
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
        LaunchError::ActionPending(_) => "launch.actionPending",
        LaunchError::UnknownRom(_) => "launch.unknownRom",
        LaunchError::DlcRequired { .. } => "launch.dlcRequired",
        LaunchError::NothingToRun => "launch.nothingToRun",
        LaunchError::NoEmulator(_) => "launch.noEmulator",
        LaunchError::ProcessorNotConfigured(_) => "processor.notConfigured",
        LaunchError::RunnerRequired => "launch.runnerRequired",
        LaunchError::InvalidPath { .. } => "launch.invalidPath",
        LaunchError::ScriptFailed { .. } => "launch.scriptFailed",
        LaunchError::ScriptTimedOut { .. } => "launch.scriptTimedOut",
        LaunchError::Overlay { code, .. } | LaunchError::Uninstall { code, .. } => code,
        LaunchError::Fs(error) => fs_code(error),
        LaunchError::Join(_) | LaunchError::Interrupted => INTERNAL,
    }
}

impl From<LibraryError> for EngineError {
    fn from(error: LibraryError) -> Self {
        Self::new(library_code(&error), error)
    }
}

impl From<CoreError> for EngineError {
    fn from(error: CoreError) -> Self {
        Self::new(domain_code(&error), error)
    }
}

impl From<StoreError> for EngineError {
    fn from(error: StoreError) -> Self {
        Self::new(store_code(&error), error)
    }
}

impl From<SavesError> for EngineError {
    fn from(error: SavesError) -> Self {
        let data = saves_data(&error);
        Self::new(saves_code(&error), error).with_data(data)
    }
}

impl From<LaunchError> for EngineError {
    fn from(error: LaunchError) -> Self {
        let data = match &error {
            LaunchError::Saves(error) => saves_data(error),
            _ => None,
        };
        Self::new(launch_code(&error), error).with_data(data)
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

fn extension_code(error: &ExtensionError) -> &'static str {
    match error {
        ExtensionError::Store(error) => store_code(error),
        ExtensionError::NotFound(_) => "extension.notFound",
        ExtensionError::NotUsable { .. } => "extension.notUsable",
        ExtensionError::Disabled(_) => "extension.disabled",
        ExtensionError::Integrity { .. } => "extension.integrity",
        ExtensionError::WrongPlatform { .. } => "extension.wrongPlatform",
        ExtensionError::TooLarge(_) => "extension.tooLarge",
        ExtensionError::NotAnOverlay(_) => "extension.notOverlay",
        ExtensionError::NotARemote(_) => "sync.notARemote",
        ExtensionError::NotADaemon(_) => "extension.callNotAllowed",
        ExtensionError::NotRunnable(_) => "extension.notRunnable",
        ExtensionError::NothingToReplace(_) => "extension.nothingToReplace",
        ExtensionError::SourceChanged(_) => "extension.sourceChanged",
        ExtensionError::ArchMismatch { .. } => "overlay.archMismatch",
        ExtensionError::PrepareFailed(_) => "overlay.prepareFailed",
        ExtensionError::PrepareTooLarge { .. } => "overlay.prepareTooLarge",
        ExtensionError::InvalidManifest(_) => "extension.invalidManifest",
        ExtensionError::UnsupportedKind { .. } => "extension.unsupportedKind",
        ExtensionError::Bundled(_) => "extension.bundled",
        ExtensionError::InvalidRepo => "extension.invalidRepo",
        ExtensionError::ReleaseNotFound => "extension.releaseNotFound",
        ExtensionError::AssetNotFound(_) => "extension.assetNotFound",
        ExtensionError::AssetAmbiguous(_) => "extension.assetAmbiguous",
        ExtensionError::InvalidToken | ExtensionError::Unauthorized => "extension.unauthorized",
        ExtensionError::RateLimited => "extension.rateLimited",
        ExtensionError::DownloadFailed(_) => "extension.downloadFailed",
        ExtensionError::BadArchive(_) => "extension.badArchive",
        ExtensionError::SourceConflict(_) => "extension.sourceConflict",
        ExtensionError::IdMismatch { .. } => "extension.idMismatch",
        ExtensionError::InUse(_) => "extension.inUse",
        ExtensionError::NotFromRelease(_) => "extension.notFromRelease",
        ExtensionError::NoConfig(_) => "extension.noConfig",
        ExtensionError::InvalidConfig { .. } => "extension.invalidConfig",
        ExtensionError::SecretStoreUnavailable(_) => "extension.secretStoreUnavailable",
        ExtensionError::Fs(error) => fs_code(error),
        ExtensionError::Io(_) => INTERNAL,
    }
}

impl From<ExtensionError> for EngineError {
    fn from(error: ExtensionError) -> Self {
        Self::new(extension_code(&error), error)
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

#[cfg(test)]
#[path = "send_tests.rs"]
mod send_tests;
