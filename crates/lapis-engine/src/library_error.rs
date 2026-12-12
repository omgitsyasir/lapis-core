//! What the library calls refuse, and the codes for it.

use std::path::PathBuf;

use lapis_fs::FsError;
use uuid::Uuid;

use crate::error::INTERNAL;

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

    #[error("the overlay binding can't be used: {0}")]
    InvalidBinding(String),

    #[error("'{0}' can't be a cache path: it needs a folder of the game's own, and no pattern")]
    InvalidCachePath(String),

    #[error("game {0} has an unfinished save restore")]
    RestorePending(Uuid),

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
        LibraryError::InvalidCachePath(_) => "library.invalidCachePath",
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
