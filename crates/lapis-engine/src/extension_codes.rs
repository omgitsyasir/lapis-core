//! The codes of extension errors (`docs/reference/errors/extensions.md`) and the `data` some
//! of them carry.

use lapis_extensions::ExtensionError;
use serde_json::{Value, json};

use crate::error::{INTERNAL, store_code};
use crate::fs_codes::fs_code;

pub(crate) fn extension_code(error: &ExtensionError) -> &'static str {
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
        ExtensionError::NoGameSettings(_) => "extension.noGameSettings",
        ExtensionError::InvalidGameSettings { .. } => "extension.invalidGameSettings",
        ExtensionError::SecretStoreUnavailable(_) => "extension.secretStoreUnavailable",
        ExtensionError::Fs(error) => fs_code(error),
        ExtensionError::Io(_) => INTERNAL,
    }
}

/// `{"paths": [...]}` for the errors that name the JSON pointers that failed.
pub(crate) fn extension_data(error: &ExtensionError) -> Option<Value> {
    match error {
        ExtensionError::InvalidConfig { paths, .. }
        | ExtensionError::InvalidGameSettings { paths, .. } => Some(json!({ "paths": paths })),
        _ => None,
    }
}
