//! Friends' key rotations, and the statements this user's own rotations made
//! (`protocol/v1/lapis-identity.md` §13). A friend's rotation is only remembered and reported:
//! nothing of the friend changes until the user accepts it. Since 0.1.0-beta.11.

use lapis_domain::{KIND_KEY_ROTATION, KeyRotationPayload, SignedEnvelope, UserId};
use lapis_store::{PendingRotation, PutOutcome, StoreError};

use super::codes::DocumentError;
use super::receive::Received;
use super::rotation_own::user_keys;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::api::require_ready;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::rotation::verified_rotations;
use crate::user_identity::view::IdentityView;
use crate::{EngineEvent, LapisEngine, Result};

/// The most own rotations a publication carries, the newest ones.
const MAX_OWN_ROTATIONS: usize = 4;

/// Takes in a rotation whose outer signature verified with the key of a known user.
pub(super) fn take(
    inner: &Inner,
    envelope: &SignedEnvelope,
    payload: &[u8],
) -> Result<Received, DocumentError> {
    let rotation = KeyRotationPayload::from_payload(payload)?;
    let old = &envelope.user_id;
    if rotation.old_user_id != *old {
        return Err(DocumentError::Invalid {
            paths: vec!["/oldUserId".to_owned()],
        });
    }
    let now = inner.documents.now_ms();
    rotation.meta().check(now)?;
    let new_key = rotation.new_key()?;
    verify_envelope(&rotation.accept, &new_key).map_err(|_| DocumentError::BadSignature)?;
    let held = inner.store.pending_rotation(old)?;
    let pending = PendingRotation {
        old_user_id: old.clone(),
        new_user_id: rotation.new_user_id.clone(),
        new_public_key: new_key,
        at_ms: rotation.at_ms,
        version: rotation.version.clone(),
        seen_at_ms: now,
        envelope: serde_json::to_string(envelope).map_err(StoreError::from)?,
    };
    if inner.store.put_pending_rotation(&pending)? == PutOutcome::Stale {
        // A statement is sent again with every hello: hearing it twice is not a fault.
        return match held {
            Some(held) if held.new_user_id == rotation.new_user_id => Ok(Received::nothing_new()),
            _ => Err(DocumentError::Stale),
        };
    }
    if held.is_none_or(|held| held.new_user_id != rotation.new_user_id) {
        inner.publish(EngineEvent::IdentityRotationSeen {
            old_user_id: old.clone(),
            new_user_id: rotation.new_user_id,
        });
    }
    Ok(Received::stored(KIND_KEY_ROTATION))
}

/// The statements by which this user's earlier identities named the next one, oldest first,
/// so that a friend who still knows an old key is told. Only those leading to the current
/// UserID.
pub(super) fn own_rotations(
    inner: &Inner,
    view: &IdentityView,
) -> Result<Vec<SignedEnvelope>, DocumentError> {
    let keys = user_keys(inner)?;
    let statements = verified_rotations(&inner.store, &keys)?.statements;
    let mut chain = Vec::new();
    let mut newer = view.user_id.clone();
    while chain.len() < MAX_OWN_ROTATIONS {
        // Only the statements on the way to the current key: a competing one names another.
        let mut newest_first = statements.iter().rev();
        let Some(found) = newest_first.find(|s| s.payload.new_user_id == newer) else {
            break;
        };
        chain.push(found.envelope.clone());
        newer = found.payload.old_user_id.clone();
    }
    chain.reverse();
    Ok(chain)
}

fn accept(inner: &Inner, old_user_id: &str, new_user_id: &str) -> Result<(), DocumentError> {
    require_ready(inner)?;
    let old = UserId::parse(old_user_id).map_err(|_| DocumentError::FriendsUnknown)?;
    let pending = inner
        .store
        .pending_rotation(&old)?
        .ok_or(DocumentError::FriendsUnknown)?;
    // Only what the user was shown: a newer statement may have replaced it since.
    if pending.new_user_id.as_str() != new_user_id {
        return Err(DocumentError::RotationMismatch);
    }
    let new = pending.new_user_id;
    inner
        .store
        .rekey_peer(&old, &new, &pending.new_public_key)?;
    // P9-core-03: re-key the friend record, the nickname and the tokens in this same step.
    inner.documents.forget_in_memory(&old);
    inner.publish(EngineEvent::FriendRotated {
        old_user_id: old,
        new_user_id: new,
    });
    Ok(())
}

impl LapisEngine {
    /// Accepts the key rotation a friend announced (`identityRotationSeen`): the friend is
    /// known by the new UserID from now on. The cached documents move with them until ones
    /// signed by the new key replace them. `new_user_id` is the one the user was shown.
    /// `friends.unknown` when no rotation of `old_user_id` is pending,
    /// `friends.rotationMismatch` when the pending one names another new UserID; neither
    /// changes anything. Needs a ready identity. Since 0.1.0-beta.11.
    pub async fn accept_rotation(&self, old_user_id: &str, new_user_id: &str) -> Result<()> {
        let (old, new) = (old_user_id.to_owned(), new_user_id.to_owned());
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| Ok(accept(inner, &old, &new)?)).await
        })
        .await
    }
}
