use std::io;
use std::path::PathBuf;

pub type Result<T, E = FsError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },

    #[error("not a folder: {}", .0.display())]
    MissingRoot(PathBuf),

    #[error("symlink or junction: {}", .0.display())]
    Symlink(PathBuf),

    #[error("not a regular file: {}", .0.display())]
    NotRegularFile(PathBuf),

    #[error("name is not UTF-8: {}", .0.display())]
    NonUtf8Name(PathBuf),

    #[error("name has a control character or backslash: {}", .0.display())]
    ForbiddenName(PathBuf),

    #[error("'{first}' and '{second}' differ only in case")]
    CaseCollision { first: String, second: String },

    #[error("an interrupted overlay change needs recovery: {}", .0.display())]
    RecoveryRequired(PathBuf),

    #[error("unreadable manifest {}: {reason}", path.display())]
    InvalidManifest { path: PathBuf, reason: String },

    #[error("invalid path '{path}': {reason}")]
    InvalidPath { path: String, reason: &'static str },

    #[error("invalid overlay provider '{0}'")]
    InvalidProvider(String),

    #[error("path is listed twice: '{0}'")]
    DuplicatePath(String),

    #[error("'{path}' already belongs to the {provider} overlay")]
    PathOwned { path: String, provider: String },

    #[error("a folder or file is in the way: {}", .0.display())]
    TargetBlocked(PathBuf),

    #[error("this title is protected: {}", reasons.join("; "))]
    ProtectedTitle { reasons: Vec<String> },

    #[error("this title has protection; the overlay needs confirmation")]
    NeedsConfirmation,

    #[error("a different backup already exists: {}", .0.display())]
    OrphanBackup(PathBuf),

    #[error("the original of '{0}' is missing or damaged")]
    BackupInvalid(String),

    #[error("originals are missing or damaged, so these stay overlaid: {}", paths.join(", "))]
    StripIncomplete { paths: Vec<String> },

    #[error("'{0}' is not a blob name")]
    InvalidBlobName(String),

    #[error("blob {expected} holds other content (hash {actual})")]
    BlobCorrupt { expected: String, actual: String },

    #[cfg(test)]
    #[error("injected failure")]
    Injected { crash: bool },
}

/// For `map_err` on an IO call on `path`.
pub(crate) fn at(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> FsError {
    let path = path.into();
    move |source| FsError::Io { path, source }
}
