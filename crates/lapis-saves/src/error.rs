use std::io;
use std::path::PathBuf;

use lapis_fs::FsError;
use lapis_store::StoreError;
use uuid::Uuid;

pub type Result<T, E = SavesError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum SavesError {
    #[error(transparent)]
    Fs(#[from] FsError),

    #[error(transparent)]
    Store(#[from] StoreError),

    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },

    #[error("unreadable {}: {source}", path.display())]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },

    #[error("there is no home folder in the environment")]
    NoHome,

    #[error("a game run through Wine or Proton needs its prefix")]
    PrefixRequired,

    #[error("no drive_c in the prefix {}", .0.display())]
    PrefixNotFound(PathBuf),

    #[error("name is not UTF-8: {}", .0.display())]
    NonUtf8Name(PathBuf),

    #[error("no snapshot '{0}'")]
    MissingSnapshot(String),

    #[error("the blob '{0}' of a snapshot is not stored here")]
    MissingBlob(String),

    #[error("snapshot '{0}' is damaged")]
    CorruptSnapshot(String),

    #[error("missing or damaged saved file {}", .0.display())]
    CorruptBlob(PathBuf),

    #[error("the snapshot's rule '{0}' has no location on this device")]
    UnresolvedRule(String),

    #[error("the file changed while it was being saved: {}", .0.display())]
    SaveChanged(PathBuf),

    #[error("symlink or junction in the way: {}", .0.display())]
    SymlinkInPath(PathBuf),

    #[error("a folder is where a file belongs: {}", .0.display())]
    TargetIsDirectory(PathBuf),

    /// Every other session was restored.
    #[error("could not restore every config session: {}", list(.failed))]
    RecoveryFailed {
        recovered: Vec<Uuid>,
        failed: Vec<(Uuid, SavesError)>,
    },

    #[error("a config profile is already applied to this game")]
    SessionActive,

    #[error("{} is swapped by game {game_id}", path.display())]
    LiveFileInUse { path: PathBuf, game_id: Uuid },

    #[error("invalid profile path '{path}': {reason}")]
    InvalidProfilePath { path: String, reason: String },

    #[error("two profile files go to {}", .0.display())]
    DuplicateLivePath(PathBuf),
}

fn list(failed: &[(Uuid, SavesError)]) -> String {
    let failed = failed.iter().map(|(game, e)| format!("game {game}: {e}"));
    failed.collect::<Vec<_>>().join("; ")
}

/// For `map_err` on an IO call on `path`.
pub(crate) fn at(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> SavesError {
    let path = path.into();
    move |source| SavesError::Io { path, source }
}

pub(crate) fn bad_json(path: impl Into<PathBuf>) -> impl FnOnce(serde_json::Error) -> SavesError {
    let path = path.into();
    move |source| SavesError::Json { path, source }
}
