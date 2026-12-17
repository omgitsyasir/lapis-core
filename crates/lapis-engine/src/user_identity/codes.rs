//! What can go wrong with the user identity, and the stable codes it is reported with
//! (`docs/reference/errors/identity.md`). No message holds a key, a passphrase or a code.

use lapis_domain::IdentityFormatError;
use lapis_extensions::SecretStoreError;
use lapis_store::StoreError;

use crate::EngineError;
use crate::error::{INTERNAL, store_code};

pub(crate) const NONE: &str = "identity.none";
pub(crate) const EXISTS: &str = "identity.exists";
pub(crate) const JOIN_EXPIRED: &str = "identity.joinExpired";
pub(crate) const BAD_GRANT: &str = "identity.badGrant";
pub(crate) const BAD_KIT: &str = "identity.badKit";
pub(crate) const WEAK_PASSPHRASE: &str = "identity.weakPassphrase";
pub(crate) const REVOKED: &str = "identity.revoked";
pub(crate) const KEYCHAIN: &str = "identity.keychain";
pub(crate) const INVALID_TRANSPORT_IDS: &str = "identity.invalidTransportIds";
/// A diagnostic only: a received identity op whose signature did not verify was skipped.
pub(crate) const BAD_SIGNATURE: &str = "identity.badSignature";
/// A diagnostic only: verified rotations replace one key by different new keys.
pub(crate) const ROTATION_CONFLICT: &str = "identity.rotationConflict";
pub(crate) const CODE_MISMATCH: &str = "join.codeMismatch";
pub(crate) const CANCELLED: &str = "join.cancelled";
pub(crate) const STALE: &str = "join.stale";
pub(crate) const TOO_MANY: &str = "join.tooMany";

#[derive(Debug, thiserror::Error)]
pub(crate) enum IdentityError {
    #[error("this device has no user identity")]
    None,
    #[error("this device already has a user identity")]
    Exists,
    #[error("the join request is unknown or has expired")]
    JoinExpired,
    #[error("the join grant is not valid for this device")]
    BadGrant,
    #[error("the recovery kit is damaged or the passphrase is wrong")]
    BadKit,
    #[error("the passphrase needs at least 12 characters")]
    WeakPassphrase,
    #[error("another device revoked this device's part of the identity")]
    Revoked,
    #[error("the system keychain failed: {0}")]
    Keychain(String),
    #[error("{0}")]
    InvalidTransportIds(String),
    #[error("a signed identity document does not verify")]
    BadSignature,
    #[error("the code does not match")]
    CodeMismatch,
    #[error("the join request was cancelled after a second wrong code")]
    Cancelled,
    #[error("the join request was already answered")]
    Stale,
    #[error("too many open join requests or devices")]
    TooMany,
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
            Self::JoinExpired => JOIN_EXPIRED,
            Self::BadGrant => BAD_GRANT,
            Self::BadKit => BAD_KIT,
            Self::WeakPassphrase => WEAK_PASSPHRASE,
            Self::Revoked => REVOKED,
            Self::Keychain(_) => KEYCHAIN,
            Self::InvalidTransportIds(_) => INVALID_TRANSPORT_IDS,
            Self::BadSignature => BAD_SIGNATURE,
            Self::CodeMismatch => CODE_MISMATCH,
            Self::Cancelled => CANCELLED,
            Self::Stale => STALE,
            Self::TooMany => TOO_MANY,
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
            // The one detail a host needs: why the request ended.
            IdentityError::Cancelled => {
                let reason = Some(serde_json::json!({"reason": "codeMismatch"}));
                Self::new(CANCELLED, &IdentityError::Cancelled).with_data(reason)
            }
            other => Self::new(other.code(), &other),
        }
    }
}
