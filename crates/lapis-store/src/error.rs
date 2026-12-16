use std::path::PathBuf;

use lapis_domain::{CoreError, HlcError, OpError};
use uuid::Uuid;

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Domain(#[from] CoreError),

    #[error(transparent)]
    Hlc(#[from] HlcError),

    #[error(transparent)]
    Op(#[from] OpError),

    #[error("no {entity} with id {id}")]
    NotFound { entity: &'static str, id: String },

    #[error("records.db is schema version {found}; this build supports up to {supported}")]
    UnsupportedSchema { found: i64, supported: usize },

    #[error("unreadable value in {column}: '{value}'")]
    Corrupt { column: &'static str, value: String },

    #[error("another engine is using this data folder: {}", .0.display())]
    AlreadyLocked(PathBuf),

    #[error("the folder '{0}' belongs to another game or transfer")]
    DestinationTaken(String),

    #[error("the game is already installed in '{}'", .0.display())]
    InstallElsewhere(PathBuf),

    #[error("game {0} is already in the library")]
    GameExists(Uuid),

    #[error("the id '{canonical_id}' already belongs to game {holder}")]
    CanonicalIdInUse { canonical_id: String, holder: Uuid },

    #[error("the folder '{0}' overlaps another game or transfer")]
    InstallDirTaken(String),

    #[error("'{}' holds files that were added by hand, which a transfer won't write over", .0.display())]
    InstallAdopted(PathBuf),

    #[error("transfer {0} can't be resumed")]
    NotResumable(Uuid),

    #[error("transfer {0} is active")]
    TransferActive(Uuid),

    #[error("game {0} is already running")]
    AlreadyRunning(Uuid),

    #[error("game {0} is being uninstalled")]
    Busy(Uuid),

    #[error("transfer {0} stopped while swapping files in: resume or discard it first")]
    HalfApplied(Uuid),

    #[error("game {game_id} has too many different stats on '{platform}'")]
    TooManyStats { game_id: Uuid, platform: String },

    #[error("'{0}' is not a blob name")]
    InvalidBlob(String),

    #[error("that is this device")]
    ThisDevice,

    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
}

impl StoreError {
    pub(crate) fn corrupt(column: &'static str, value: impl ToString) -> Self {
        Self::Corrupt {
            column,
            value: value.to_string(),
        }
    }

    pub(crate) fn not_found(entity: &'static str, id: impl ToString) -> Self {
        Self::NotFound {
            entity,
            id: id.to_string(),
        }
    }
}
