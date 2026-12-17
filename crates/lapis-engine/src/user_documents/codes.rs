//! What can go wrong with the signed documents, and the stable codes it is reported with
//! (`docs/reference/errors/documents.md`). No message holds a document's content, a key or an
//! avatar's bytes: the paths of `document.invalid` are JSON Pointers into the document.

use lapis_domain::{AvatarProblem, DocumentFormatError};
use lapis_fs::FsError;
use lapis_store::StoreError;
use serde_json::json;

use crate::EngineError;
use crate::error::{INTERNAL, store_code};
use crate::user_identity::IdentityError;

pub(crate) const INVALID: &str = "document.invalid";
pub(crate) const TOO_LARGE: &str = "document.tooLarge";
pub(crate) const AVATAR_INVALID: &str = "avatar.invalid";
pub(crate) const AVATAR_UNKNOWN: &str = "avatar.unknown";
pub(crate) const BAD_SIGNATURE: &str = "document.badSignature";
pub(crate) const STALE: &str = "document.stale";
pub(crate) const FRIENDS_UNKNOWN: &str = "friends.unknown";
pub(crate) const FRIENDS_ROTATION_MISMATCH: &str = "friends.rotationMismatch";
pub(crate) const FRIENDS_TOO_LARGE: &str = "friends.tooLarge";
/// A diagnostic only: messages of a sender over the rate limit were dropped.
pub(crate) const RATE_LIMITED: &str = "friends.rateLimited";

#[derive(Debug, thiserror::Error)]
pub(crate) enum DocumentError {
    #[error("the document is invalid")]
    Invalid { paths: Vec<String> },
    #[error("the document is over the size limit")]
    TooLarge,
    #[error("the avatar is not valid: {}", .0.reason())]
    Avatar(AvatarProblem),
    #[error("the document's signature does not verify")]
    BadSignature,
    #[error("a newer or equal version of the document is held")]
    Stale,
    #[error("that user is not a friend")]
    FriendsUnknown,
    #[error("the pending key rotation names another new UserID")]
    RotationMismatch,
    #[error("no avatar with that hash is known")]
    AvatarUnknown,
    #[error("the message is over the size a transport carries")]
    FriendsTooLarge,
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the blob store failed: {0}")]
    Blob(#[from] FsError),
}

impl From<DocumentFormatError> for DocumentError {
    fn from(error: DocumentFormatError) -> Self {
        match error {
            DocumentFormatError::Invalid { paths } => Self::Invalid { paths },
            DocumentFormatError::TooLarge { .. } => Self::TooLarge,
            DocumentFormatError::Avatar(problem) => Self::Avatar(problem),
        }
    }
}

impl DocumentError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => INVALID,
            Self::TooLarge => TOO_LARGE,
            Self::Avatar(_) => AVATAR_INVALID,
            Self::AvatarUnknown => AVATAR_UNKNOWN,
            Self::BadSignature => BAD_SIGNATURE,
            Self::Stale => STALE,
            Self::FriendsUnknown => FRIENDS_UNKNOWN,
            Self::RotationMismatch => FRIENDS_ROTATION_MISMATCH,
            Self::FriendsTooLarge => FRIENDS_TOO_LARGE,
            Self::Identity(error) => error.code(),
            Self::Store(error) => store_code(error),
            Self::Blob(_) => INTERNAL,
        }
    }
}

impl From<DocumentError> for EngineError {
    fn from(error: DocumentError) -> Self {
        let data = match &error {
            DocumentError::Invalid { paths } => Some(json!({ "paths": paths })),
            DocumentError::Avatar(problem) => Some(json!({ "reason": problem.reason() })),
            _ => None,
        };
        match error {
            DocumentError::Identity(error) => error.into(),
            other => Self::new(other.code(), &other).with_data(data),
        }
    }
}

#[cfg(test)]
#[path = "codes_tests.rs"]
mod codes_tests;
