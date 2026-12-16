use lapis_domain::{CoreError, MachineArch};
use lapis_fs::FsError;
use lapis_store::StoreError;

pub type Result<T, E = ExtensionError> = std::result::Result<T, E>;

impl From<CoreError> for ExtensionError {
    /// What reading or checking a manifest found.
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::UnsupportedKind(kind) => Self::UnsupportedKind { kind },
            CoreError::InvalidManifest(reason) => Self::InvalidManifest(reason),
            other => Self::InvalidManifest(other.to_string()),
        }
    }
}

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

    /// A file is missing, changed, of the wrong size, unlisted, or a link.
    #[error("extension '{id}' failed its integrity check: {reason}")]
    Integrity { id: String, reason: String },

    #[error("extension '{id}' is not made for {platform}")]
    WrongPlatform { id: String, platform: String },

    /// Over a file count or size limit.
    #[error("the package is too large: {0}")]
    TooLarge(String),

    #[error("extension '{0}' is disabled")]
    Disabled(String),

    #[error("extension '{0}' is not an overlay pack")]
    NotAnOverlay(String),

    /// Asked for as a sync remote, but its manifest is not of kind `Remote`.
    #[error("extension '{0}' is not a Remote extension")]
    NotARemote(String),

    /// Asked for as a long-lived program, but its manifest is not of kind `Remote` or `Service`.
    #[error("{0} is not a Remote or Service extension")]
    NotADaemon(String),

    #[error("extension '{0}' has no program that can be run")]
    NotRunnable(String),

    #[error("nothing in the game folder is replaced by '{0}'")]
    NothingToReplace(String),

    #[error("'{0}' changed while it was applied, so the overlay was removed")]
    SourceChanged(String),

    /// The pack's rules for a game file carry `arch`, and none is for its machine.
    #[error("no overlay rule fits '{path}', built for {}", found.map_or("an unreadable machine", MachineArch::name))]
    ArchMismatch {
        path: String,
        found: Option<MachineArch>,
    },

    /// The pack's `prepare` failed, timed out, or returned files that can't be used.
    #[error("the overlay's prepare failed: {0}")]
    PrepareFailed(String),

    /// The files `prepare` staged are larger in total than allowed.
    #[error("the overlay's prepare staged {bytes} bytes, more than the {limit} allowed")]
    PrepareTooLarge { bytes: u64, limit: u64 },

    #[error("invalid lapis-extension.json: {0}")]
    InvalidManifest(String),

    /// A kind only manifest schema version 1 had, which nothing runs.
    #[error("unsupported kind '{kind}'")]
    UnsupportedKind { kind: String },

    #[error("extension '{0}' came with the app and can't be uninstalled; disable it instead")]
    Bundled(String),

    /// Without what was given, which may be an address with a token in it.
    #[error("the repository must be given as owner/repo")]
    InvalidRepo,

    #[error("the token holds spaces or control characters")]
    InvalidToken,

    #[error("release not found; a private repository needs a token")]
    ReleaseNotFound,

    #[error("no release asset matches '{0}'")]
    AssetNotFound(String),

    #[error("more than one asset of release '{0}' matches")]
    AssetAmbiguous(String),

    #[error("GitHub refused the token")]
    Unauthorized,

    #[error("GitHub's rate limit is used up")]
    RateLimited,

    #[error("download failed: {0}")]
    DownloadFailed(String),

    #[error("the archive can't be installed: {0}")]
    BadArchive(String),

    #[error("extension '{0}' is already installed from somewhere else")]
    SourceConflict(String),

    #[error("the release holds extension '{found}', not '{expected}'")]
    IdMismatch { expected: String, found: String },

    #[error("extension '{0}' has files in use")]
    InUse(String),

    #[error("extension '{0}' was not installed from a release")]
    NotFromRelease(String),

    /// Its manifest declares no `configSchema`.
    #[error("extension '{0}' has no config")]
    NoConfig(String),

    /// The config doesn't fit the extension's schema; each problem names a JSON pointer.
    #[error("invalid config for extension '{id}': {}", problems.join("; "))]
    InvalidConfig {
        id: String,
        problems: Vec<String>,
        /// The failing JSON pointers, deduplicated, in order.
        paths: Vec<String>,
    },

    /// Its manifest declares no `gameSettingsSchema`.
    #[error("extension '{0}' declares no gameSettingsSchema")]
    NoGameSettings(String),

    /// Game settings that don't fit the extension's `gameSettingsSchema`.
    #[error("invalid game settings for extension '{id}': {}", problems.join("; "))]
    InvalidGameSettings {
        id: String,
        problems: Vec<String>,
        /// The failing JSON pointers, deduplicated, in order.
        paths: Vec<String>,
    },

    /// The system keychain can't be used; the text never holds a secret.
    #[error("the system keychain is unavailable: {0}")]
    SecretStoreUnavailable(String),
}
