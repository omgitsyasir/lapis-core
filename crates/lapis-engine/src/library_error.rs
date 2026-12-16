//! What the library calls refuse, and the codes for it.

use std::path::PathBuf;

use lapis_extensions::ExtensionError;
use lapis_fs::FsError;
use lapis_store::StoreError;
use lapis_transfers::ProviderError;
use uuid::Uuid;

use crate::error::{EngineError, INTERNAL};

/// What a library call refuses.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LibraryError {
    #[error("launch action '{name}' can't be used: {reason}")]
    InvalidAction { name: String, reason: &'static str },

    #[error("the DLC list can't be used: {0}")]
    InvalidDlc(&'static str),

    #[error("the achievement can't be used: {0}")]
    InvalidAchievement(&'static str),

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

    #[error("the {hook} script can't be used: {reason}")]
    InvalidScript { hook: &'static str, reason: String },

    #[error("game {0} is not installed here")]
    NotInstalledHere(Uuid),

    #[error("the overlay binding can't be used: {0}")]
    InvalidBinding(String),

    #[error("'{0}' can't be a cache path: it needs a folder of the game's own, and no pattern")]
    InvalidCachePath(String),

    #[error("the processor tool '{id}' can't be used: {reason}")]
    InvalidProcessorTool { id: String, reason: String },

    #[error("the processor choice can't be used: {0}")]
    InvalidProcessorConfig(String),

    #[error("game {0} has an unfinished save restore")]
    RestorePending(Uuid),

    #[error("no enabled metadata provider serves '{0}' games")]
    NoMetadataProvider(String),

    #[error("the metadata of game {0} is already being refreshed")]
    MetadataBusy(Uuid),

    #[error("the metadata refresh was cancelled")]
    MetadataCancelled,

    #[error("what the metadata provider sent can't be used: {0}")]
    MetadataInvalid(String),

    #[error("{0}")]
    MetadataFailed(String),

    #[error("the metadata provider for '{0}' games can't search or discover")]
    MetadataUnsupported(String),

    #[error(transparent)]
    InvalidVersion(#[from] lapis_domain::VersionError),

    #[error("the metadata provider for '{0}' games can't report versions")]
    VersionUnsupported(String),

    #[error("a snapshot reason is a lowercase letter, then up to 31 letters and digits")]
    InvalidReason,

    #[error("the search can't be used: {0}")]
    InvalidQuery(&'static str),

    #[error(transparent)]
    InvalidDetails(#[from] lapis_domain::UserDetailsError),

    #[error("'{0}' takes in far more than one game's files")]
    RuleTooWide(String),

    #[error("'{path}' can't be used: {reason}")]
    InvalidRulePattern { path: String, reason: &'static str },

    #[error("'{0}' is not a known achievement file format")]
    UnknownAchievementFormat(String),

    #[error(transparent)]
    Fs(#[from] FsError),
}

pub(crate) fn library_code(error: &LibraryError) -> &'static str {
    match error {
        LibraryError::InvalidAction { .. } => "library.invalidAction",
        LibraryError::InvalidDlc(_) => "library.invalidDlc",
        LibraryError::InvalidAchievement(_) => "library.invalidAchievement",
        LibraryError::InvalidBinding(_) => "overlay.invalidBinding",
        LibraryError::InvalidSavePath(_) => "library.invalidSavePath",
        LibraryError::InvalidScript { .. } => "script.invalid",
        LibraryError::NotInstalledHere(_) => "game.notInstalled",
        LibraryError::InvalidCachePath(_) => "library.invalidCachePath",
        LibraryError::InvalidProcessorTool { .. } => "processor.invalidTool",
        LibraryError::InvalidProcessorConfig(_) => "processor.invalidConfig",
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
        LibraryError::NoMetadataProvider(_) => "metadata.noProvider",
        LibraryError::MetadataBusy(_) => "metadata.busy",
        LibraryError::MetadataCancelled => "metadata.cancelled",
        LibraryError::MetadataInvalid(_) => "metadata.invalid",
        LibraryError::MetadataFailed(_) => "metadata.failed",
        LibraryError::MetadataUnsupported(_) => "metadata.unsupported",
        LibraryError::InvalidQuery(_) => "metadata.invalidQuery",
        LibraryError::InvalidVersion(_) => "version.invalid",
        LibraryError::VersionUnsupported(_) => "version.unsupported",
        LibraryError::InvalidReason => "saves.invalidReason",
        LibraryError::InvalidDetails(_) => "game.invalidDetails",
        LibraryError::RuleTooWide(_) => "rules.tooWide",
        LibraryError::InvalidRulePattern { .. } => "rules.invalidPattern",
        LibraryError::UnknownAchievementFormat(_) => "achievements.unknownFormat",
        LibraryError::Fs(_) => INTERNAL,
    }
}

pub(crate) fn game_not_found(id: Uuid) -> StoreError {
    let id = id.to_string();
    StoreError::NotFound { entity: "game", id }
}

/// What a metadata refresh says when the extension `provider` gives no description.
pub(crate) fn provider_failure(error: ProviderError, provider: &str) -> EngineError {
    match error.code.as_str() {
        "sidecar.cancelled" => LibraryError::MetadataCancelled.into(),
        "sidecar.unsupported" => LibraryError::MetadataUnsupported(provider.to_owned()).into(),
        "sidecar.protocol" => LibraryError::MetadataInvalid(error.message).into(),
        "extension.unusable" => ExtensionError::NotUsable {
            id: provider.to_owned(),
            reason: error.message,
        }
        .into(),
        code => LibraryError::MetadataFailed(format!("{code}: {}", error.message)).into(),
    }
}

/// What a `version` check says when the extension `provider` gives no answer.
pub(crate) fn version_failure(error: ProviderError, provider: &str) -> EngineError {
    if error.code == "sidecar.unsupported" {
        return LibraryError::VersionUnsupported(provider.to_owned()).into();
    }
    provider_failure(error, provider)
}
