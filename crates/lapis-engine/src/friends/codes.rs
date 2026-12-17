//! What can go wrong with friends and invites, and the stable codes it is reported with
//! (`docs/reference/errors/documents.md`). No message holds a secret or a message's bytes.

use lapis_store::StoreError;
use serde_json::json;

use crate::EngineError;
use crate::user_documents::codes::{DocumentError, FRIENDS_UNKNOWN, INVALID};
use crate::user_identity::IdentityError;

pub(crate) const BLOCKED: &str = "friends.blocked";
pub(crate) const NO_TRANSPORT: &str = "friends.noTransport";
pub(crate) const TRANSPORT_FAILED: &str = "friends.transportFailed";
/// A diagnostic only: an incoming request beyond the 50 kept was dropped.
pub(crate) const TOO_MANY_REQUESTS: &str = "friends.tooManyRequests";
pub(crate) const INVITE_EXPIRED: &str = "invite.expired";
pub(crate) const INVITE_USED: &str = "invite.used";
pub(crate) const INVITE_INVALID: &str = "invite.invalid";

#[derive(Debug, thiserror::Error)]
#[allow(dead_code)] // The invites and the transport raise the rest.
pub(crate) enum FriendError {
    #[error("that user is not known")]
    Unknown,
    #[error("that user is blocked")]
    Blocked,
    #[error("the nickname is not valid")]
    Nickname,
    #[error("no extension that carries friend messages is available")]
    NoTransport,
    #[error("the transport failed: {code}")]
    TransportFailed { code: String, retryable: bool },
    #[error("too many friend requests are waiting")]
    TooManyRequests,
    #[error("the invite has expired")]
    InviteExpired,
    #[error("the invite was used already")]
    InviteUsed,
    #[error("the invite is not valid")]
    InviteInvalid { paths: Vec<String> },
    #[error(transparent)]
    Document(#[from] DocumentError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<lapis_domain::DocumentFormatError> for FriendError {
    fn from(error: lapis_domain::DocumentFormatError) -> Self {
        Self::Document(error.into())
    }
}

impl From<FriendError> for EngineError {
    fn from(error: FriendError) -> Self {
        let (code, data) = match error {
            FriendError::Document(error) => return error.into(),
            FriendError::Identity(error) => return error.into(),
            FriendError::Store(error) => return DocumentError::Store(error).into(),
            FriendError::Unknown => (FRIENDS_UNKNOWN, None),
            FriendError::Blocked => (BLOCKED, None),
            FriendError::Nickname => (INVALID, Some(json!({ "paths": ["/nickname"] }))),
            FriendError::NoTransport => (NO_TRANSPORT, None),
            FriendError::TransportFailed {
                ref code,
                retryable,
            } => (
                TRANSPORT_FAILED,
                Some(json!({ "code": code, "retryable": retryable })),
            ),
            FriendError::TooManyRequests => (TOO_MANY_REQUESTS, None),
            FriendError::InviteExpired => (INVITE_EXPIRED, None),
            FriendError::InviteUsed => (INVITE_USED, None),
            FriendError::InviteInvalid { ref paths } => {
                (INVITE_INVALID, Some(json!({ "paths": paths })))
            }
        };
        Self::new(code, &error).with_data(data)
    }
}
