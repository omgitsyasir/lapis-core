//! Whose documents are accepted: what a transport says of a sender, and the two calls that
//! make a user known or forget them (`protocol/v1/lapis-identity.md` §13.1). P9-core-03 calls
//! them when it makes and removes friend records. Since 0.1.0-beta.11.

use lapis_domain::UserId;

use super::codes::DocumentError;
use crate::engine::Inner;

/// Where received bytes came from, as far as the transport proved it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Peer {
    /// The user whose live certificate holds the transport; `None` when unknown.
    pub user_id: Option<UserId>,
    /// The certified device, when the transport names it; `ownPresence` counts only with it.
    pub device_id: Option<String>,
}

/// Accepts documents of `user_id`, verified with `public_key` from now on. A UserID that is
/// not the hash of the key is `document.invalid`. Idempotent.
#[allow(dead_code)] // P9-core-03 calls it; the tests do now.
pub(crate) fn register_peer(
    inner: &Inner,
    user_id: &UserId,
    public_key: &[u8; 32],
) -> Result<(), DocumentError> {
    if UserId::from_public_key(public_key) != *user_id {
        return Err(DocumentError::Invalid {
            paths: vec!["/publicKey".to_owned()],
        });
    }
    let now = inner.documents.now_ms();
    Ok(inner.store.put_peer(user_id, public_key, now)?)
}

/// Forgets `user_id` (a removed or blocked friend): the peer, the cached documents, the
/// avatar row, a pending rotation and what is held in memory. True when the user was known.
#[allow(dead_code)] // P9-core-03 calls it; the tests do now.
pub(crate) fn forget_peer(inner: &Inner, user_id: &UserId) -> Result<bool, DocumentError> {
    let known = inner.store.remove_peer(user_id)?;
    inner.documents.forget_in_memory(user_id);
    Ok(known)
}
