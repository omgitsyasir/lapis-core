//! What can go wrong with the user identity, and the stable codes it is reported with
//! (`docs/reference/errors/identity.md`). No message holds a key, a passphrase or a code.

use lapis_domain::IdentityFormatError;
use lapis_extensions::SecretStoreError;
use lapis_store::StoreError;

use crate::EngineError;
use crate::error::{INTERNAL, store_code};

pub(crate) const NONE: &str = "identity.none";
pub(crate) const EXISTS: &str = "identity.exists";
pub(crate) const KEY_MISSING: &str = "identity.keyMissing";
pub(crate) const KEYCHAIN: &str = "identity.keychain";
pub(crate) const INVALID_TRANSPORT_IDS: &str = "identity.invalidTransportIds";
/// A diagnostic only: a received identity op whose signature did not verify was skipped.
pub(crate) const BAD_SIGNATURE: &str = "identity.badSignature";

#[derive(Debug, thiserror::Error)]
pub(crate) enum IdentityError {
    #[error("this device has no user identity")]
    None,
    #[error("this device already has a user identity")]
    Exists,
    #[error("this device's identity is recorded but its key is not in the keychain")]
    KeyMissing,
    #[error("the system keychain failed: {0}")]
    Keychain(String),
    #[error("{0}")]
    InvalidTransportIds(String),
    #[error("a signed identity document does not verify")]
    BadSignature,
    #[error("the system could not supply random bytes")]
    Random,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Format(#[from] IdentityFormatError),
    /// An error that already has its code, like `sync.thisDevice`.
    #[error(transparent)]
    Engine(#[from] EngineError),
}

impl From<SecretStoreError> for IdentityError {
    fn from(error: SecretStoreError) -> Self {
        Self::Keychain(error.to_string())
    }
}

impl IdentityError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::None => NONE,
            Self::Exists => EXISTS,
            Self::KeyMissing => KEY_MISSING,
            Self::Keychain(_) => KEYCHAIN,
            Self::InvalidTransportIds(_) => INVALID_TRANSPORT_IDS,
            Self::BadSignature => BAD_SIGNATURE,
            Self::Store(error) => store_code(error),
            Self::Engine(error) => error.code,
            Self::Random | Self::Format(_) => INTERNAL,
        }
    }
}

impl From<IdentityError> for EngineError {
    fn from(error: IdentityError) -> Self {
        match error {
            IdentityError::Engine(error) => error,
            other => Self::new(other.code(), &other),
        }
    }
}
