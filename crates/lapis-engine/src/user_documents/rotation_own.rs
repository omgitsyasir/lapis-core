//! The repair of a key rotation 0.1.0-beta.11 left unpromoted (`protocol/v1/lapis-identity.md`
//! §13): the new key was kept in the keychain first, as `user-key-next`. Rotating a key is
//! deferred 0.6.0.

use lapis_domain::{DiagnosticLevel, DiagnosticSource, OpKind, UserKeyRecord};
use lapis_store::StoreError;

use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::IdentityError;
use crate::user_identity::keys::{delete_next_key, load_next_key, store_user_key};
use crate::user_identity::rotation::verified_rotations;

/// The keys of the `userKey` ops that are well formed, with their records.
pub(super) fn user_keys(inner: &Inner) -> Result<Vec<(UserKeyRecord, [u8; 32])>, StoreError> {
    let mut keys = Vec::new();
    for row in inner.store.identity_all_versions(OpKind::UserKey)? {
        let record = row
            .value
            .and_then(|v| serde_json::from_value::<UserKeyRecord>(v).ok());
        let checked = record.and_then(|r| Some((r.checked_public_key().ok()?, r)));
        if let Some((key, record)) = checked.filter(|(_, r)| r.user_id.as_str() == row.entity) {
            keys.push((record, key));
        }
    }
    Ok(keys)
}

/// Promotes `user-key-next` to `user-key` when a verified rotation names it, and drops it when
/// none does (a crash before the write: it was never the user's). Idempotent; true when a key
/// was promoted. Touches the keychain only when the log holds a rotation. The caller holds
/// the identity lock.
pub(crate) fn finish_rotation(inner: &Inner) -> Result<bool, IdentityError> {
    if inner.store.identity_ops(OpKind::KeyRotation)?.is_empty() {
        return Ok(false);
    }
    let secrets = &*inner.identity.secrets;
    let Some(next) = load_next_key(secrets)? else {
        return Ok(false);
    };
    let keys = user_keys(inner)?;
    let named = verified_rotations(&inner.store, &keys)?
        .statements
        .iter()
        .any(|r| r.payload.new_user_id == next.user_id());
    if named {
        store_user_key(secrets, &next)?;
    }
    delete_next_key(secrets)?;
    Ok(named)
}

/// Finishes a rotation an earlier run left unpromoted, once the engine is assembled. A
/// failure is logged and left for the next run.
pub(crate) async fn finish_rotation_at_open(inner: &std::sync::Arc<Inner>) {
    let Ok(_one) = inner.enter() else { return };
    let _lock = inner.identity.lock.lock().await;
    let outcome = blocking(inner, |inner| Ok(finish_rotation(inner)?)).await;
    if let Err(error) = outcome {
        let message = format!("a key rotation could not be finished: {error}");
        let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
        let entry = crate::diagnostics::entry(level, source, error.code, message, None);
        inner.log.write(vec![entry]);
    }
}
