//! The key rotations the op log holds that verify (`protocol/v1/lapis-identity.md` §13): signed
//! by the old key, accepted by the new one in a nested envelope. None of them is preferred: a
//! key is replaced once any rotation of it verifies, and a key that a rotation names stays the
//! user's whatever else was signed with the key it replaced. Since 0.1.0-beta.11.

use std::collections::{BTreeSet, HashSet};

use lapis_domain::{
    Hlc, KIND_KEY_ROTATION, KeyRotationPayload, OpKind, SignedEnvelope, UserId, UserKeyRecord,
};
use lapis_store::{Store, StoreError};

use super::keys::verify_envelope;

/// A rotation whose two signatures verify.
#[derive(Debug, Clone)]
pub(crate) struct VerifiedRotation {
    pub payload: KeyRotationPayload,
    /// The statement as the old key signed it.
    #[allow(dead_code)] // deferred 0.6.0
    pub envelope: SignedEnvelope,
}

/// Every verified rotation. A user whose devices rotated apart, or whose old key someone
/// else signed with, has more than one for that key.
#[derive(Debug, Default)]
pub(crate) struct Rotations {
    pub statements: Vec<VerifiedRotation>,
}

impl Rotations {
    /// Whether a verified rotation replaces the key of `id`.
    pub(crate) fn replaces(&self, id: &UserId) -> bool {
        self.statements.iter().any(|r| &r.payload.old_user_id == id)
    }

    /// Every UserID a verified rotation speaks of.
    pub(crate) fn ids(&self) -> impl Iterator<Item = &UserId> {
        self.statements
            .iter()
            .flat_map(|r| [&r.payload.old_user_id, &r.payload.new_user_id])
    }

    /// The new UserIDs that compete with the identity `own`: named for a key that `own` is
    /// or descends from, where that key was rotated to more than one, and not on the way to
    /// `own`.
    pub(crate) fn conflicts(&self, own: &UserId) -> BTreeSet<UserId> {
        let mut line = HashSet::from([own]);
        let mut grew = true;
        while grew {
            grew = false;
            for r in &self.statements {
                if line.contains(&r.payload.new_user_id) {
                    grew |= line.insert(&r.payload.old_user_id);
                }
            }
        }
        let forked = |r: &KeyRotationPayload| {
            self.statements.iter().any(|other| {
                other.payload.old_user_id == r.old_user_id
                    && other.payload.new_user_id != r.new_user_id
            })
        };
        self.statements
            .iter()
            .map(|r| &r.payload)
            .filter(|r| line.contains(&r.old_user_id) && !line.contains(&r.new_user_id))
            .filter(|r| forked(r))
            .map(|r| r.new_user_id.clone())
            .collect()
    }
}

/// Every `keyRotation` op that verifies: the outer envelope with the old key (named by a
/// `userKey` record among `keys`), the nested accept with the new key it names. Ops that do
/// not are left out, so a garbled one never hides a good one.
pub(crate) fn verified_rotations(
    store: &Store,
    keys: &[(UserKeyRecord, [u8; 32])],
) -> Result<Rotations, StoreError> {
    let mut found = Rotations::default();
    for row in store.identity_all_versions(OpKind::KeyRotation)? {
        let Some(value) = row.value else { continue };
        let Ok(envelope) = serde_json::from_value::<SignedEnvelope>(value) else {
            continue;
        };
        if let Some(payload) = read_rotation(&envelope, &row.entity, keys)
            && !found.statements.iter().any(|f| f.payload == payload)
        {
            found
                .statements
                .push(VerifiedRotation { payload, envelope });
        }
    }
    Ok(found)
}

fn read_rotation(
    envelope: &SignedEnvelope,
    entity: &str,
    keys: &[(UserKeyRecord, [u8; 32])],
) -> Option<KeyRotationPayload> {
    if envelope.kind != KIND_KEY_ROTATION || envelope.user_id.as_str() != entity {
        return None;
    }
    let old: &UserId = &envelope.user_id;
    let (_, old_public) = keys.iter().find(|(record, _)| &record.user_id == old)?;
    let bytes = verify_envelope(envelope, old_public).ok()?;
    let payload = KeyRotationPayload::from_payload(&bytes).ok()?;
    let new_public = payload.new_key().ok()?;
    payload.version.parse::<Hlc>().ok()?;
    let fits = &payload.old_user_id == old;
    (fits && verify_envelope(&payload.accept, &new_public).is_ok()).then_some(payload)
}
