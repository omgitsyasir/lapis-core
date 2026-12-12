use lapis_fs::FsError;
use lapis_store::StoreError;

pub type Result<T, E = ExtensionError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum ExtensionError {
    #[error(transparent)]
    Store(#[from] StoreError),

    #[error(transparent)]
    Fs(#[from] FsError),

    #[error("file error: {0}")]
    Io(#[from] std::io::Error),

    #[error("no extension '{0}'")]
    NotFound(String),

    #[error("extension '{id}' can't be used: {reason}")]
    NotUsable { id: String, reason: String },

    #[error("extension '{0}' is disabled")]
    Disabled(String),

    #[error("extension '{0}' only carries data and needs no approval")]
    NotExecutable(String),

    #[error("extension '{0}' is not an overlay pack with files to replace")]
    NotAnOverlay(String),

    #[error("extension '{0}' has no program that can be run")]
    NotRunnable(String),

    #[error("not a base64 ed25519 public key")]
    InvalidPublisherKey,

    #[error("nothing in the game folder is replaced by '{0}'")]
    NothingToReplace(String),

    #[error("'{0}' changed while it was applied, so the overlay was removed")]
    SourceChanged(String),
}
