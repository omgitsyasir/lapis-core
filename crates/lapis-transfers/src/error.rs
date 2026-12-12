use std::path::PathBuf;

use lapis_domain::CoreError;
use lapis_fs::FsError;
use lapis_store::StoreError;
use uuid::Uuid;

pub type Result<T, E = ManagerError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    #[error(transparent)]
    Store(#[from] StoreError),

    #[error(transparent)]
    Fs(#[from] FsError),

    #[error(transparent)]
    Domain(#[from] CoreError),

    #[error("no provider for '{0}'")]
    UnknownProvider(String),

    #[error("can't install into '{}': {reason}", path.display())]
    InvalidDestination { path: PathBuf, reason: &'static str },

    #[error("no transfer with id {0}")]
    NotFound(Uuid),

    #[error("transfer {0} can't be paused now")]
    NotPausable(Uuid),

    #[error("transfer {0} is too far along to cancel")]
    TooLateToCancel(Uuid),

    #[error("transfer {0} left a half-applied install; resume or discard it first")]
    HalfApplied(Uuid),

    #[error("the transfer manager is shutting down")]
    ShuttingDown,

    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("background task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

/// For `map_err` on an IO call on `path`.
pub(crate) fn at(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> ManagerError {
    let path = path.into();
    move |source| ManagerError::Io { path, source }
}
