//! Which messages a record lets in, decided before any signature is checked.

use lapis_domain::{FriendState, KIND_AVATAR_CHUNK, KIND_HELLO, KIND_PROFILE, UserId};
use lapis_store::{Store, StoreError};

use super::records::state_of;

/// What a request either way may send.
const PENDING: [&str; 3] = [KIND_PROFILE, KIND_AVATAR_CHUNK, KIND_HELLO];

pub(crate) fn blocked(store: &Store, user: &UserId) -> Result<bool, StoreError> {
    Ok(state_of(store, user)? == Some(FriendState::Blocked))
}

/// Whether a message of `kind` signed by `signer` goes on. A user without a record is not
/// decided here.
pub(crate) fn admits(store: &Store, signer: &UserId, kind: &str) -> Result<bool, StoreError> {
    Ok(match state_of(store, signer)? {
        Some(FriendState::Blocked) => false,
        Some(FriendState::Incoming | FriendState::Outgoing) => PENDING.contains(&kind),
        Some(FriendState::Friend) | None => true,
    })
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
