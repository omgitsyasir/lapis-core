//! `rotate_user_key` and the repair of an interrupted rotation (`protocol/v1/lapis-identity.md`
//! §13). The new key is kept in the keychain first, as `user-key-next`; one store write then
//! makes the rotation (the new `userKey`, this device's certificate under it, the signed
//! `keyRotation`, the profile and settings carried over); promotion to `user-key` is last, and
//! `finish_rotation` repairs a promotion that did not happen. Since 0.1.0-beta.11.

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_domain::{
    IdentitySettingsPayload, KIND_IDENTITY_SETTINGS, KIND_KEY_ROTATION, KIND_KEY_ROTATION_ACCEPT,
    KIND_PROFILE, KeyRotationPayload, OpKind, RotationAccept, UserKeyRecord, base64url_encode,
    certificate_entity, check_payload_size,
};
use lapis_store::StoreError;

use super::codes::DocumentError;
use super::own_profile::{load_own, load_settings};
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::api::{current_state, load, own_transport_ids, require_ready, set_op};
use crate::user_identity::keys::{
    UserKey, delete_next_key, load_next_key, new_serial, store_next_key, store_user_key,
};
use crate::user_identity::rotation::verified_rotations;
use crate::user_identity::view::IdentityView;
use crate::user_identity::{IdentityError, IdentityState};
use crate::{EngineEvent, LapisEngine, Result};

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

/// The ops of the rotation, in the order they are written.
fn rotation_ops(
    inner: &Inner,
    view: &IdentityView,
    old: &UserKey,
    new: &UserKey,
) -> Result<Vec<(OpKind, String, lapis_domain::OpChange)>, DocumentError> {
    let now = inner.documents.now_ms();
    let (old_id, new_id) = (view.user_id.clone(), new.user_id());
    let settings = load_settings(&inner.store, view, now)?;
    let certificate = new.certify(
        &inner.device_id,
        own_transport_ids(&inner.store)?,
        &new_serial()?,
        now,
    )?;
    let record = RotationAccept {
        old_user_id: old_id.clone(),
        new_user_id: new_id.clone(),
        at_ms: now,
    };
    let accepted = serde_json::to_vec(&record).map_err(StoreError::from)?;
    let rotation = KeyRotationPayload {
        version: inner.store.next_version()?.to_string(),
        issued_at_ms: now,
        old_user_id: old_id.clone(),
        new_user_id: new_id.clone(),
        new_public_key: base64url_encode(&new.public()),
        at_ms: now,
        accept: new.sign_envelope(KIND_KEY_ROTATION_ACCEPT, &accepted)?,
    };
    rotation.check()?;
    let rotation = old.sign_envelope(KIND_KEY_ROTATION, &rotation.to_payload()?)?;
    let document = IdentitySettingsPayload::new(inner.store.next_version()?, now, &settings);
    let signed_settings = new.sign_envelope(KIND_IDENTITY_SETTINGS, &document.to_payload()?)?;
    inner.documents.note_settings(&document.version);
    let mut ops = vec![
        (
            OpKind::UserKey,
            new_id.to_string(),
            set_op(&new.record(now))?,
        ),
        (
            OpKind::DeviceCertificate,
            certificate_entity(&new_id, &inner.device_id),
            set_op(&certificate)?,
        ),
        (OpKind::KeyRotation, old_id.to_string(), set_op(&rotation)?),
        (
            OpKind::IdentitySettings,
            new_id.to_string(),
            set_op(&signed_settings)?,
        ),
    ];
    if let Some((mut profile, _)) = load_own(&inner.store, view, now)? {
        profile.version = inner.store.next_version()?.to_string();
        profile.issued_at_ms = now;
        profile.relay = settings.relay;
        profile.check()?;
        let bytes = profile.to_payload()?;
        check_payload_size(bytes.len())?;
        let envelope = new.sign_envelope(KIND_PROFILE, &bytes)?;
        inner.documents.note_profile(&profile.version);
        ops.push((OpKind::Profile, new_id.to_string(), set_op(&envelope)?));
    }
    Ok(ops)
}

fn rotate(inner: &Inner) -> Result<IdentityState, DocumentError> {
    let view = require_ready(inner)?;
    let old = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let secrets = &*inner.identity.secrets;
    let new = UserKey::generate()?;
    // First: when the keychain refuses, nothing has been written.
    store_next_key(secrets, &new)?;
    let written = rotation_ops(inner, &view, old, &new)
        .and_then(|ops| Ok(inner.store.write_identity_ops(ops)?));
    if let Err(error) = written {
        let _ = delete_next_key(secrets);
        return Err(error);
    }
    // The rotation is in the log: an interruption from here on is repaired by
    // `finish_rotation`, which promotes the key.
    store_user_key(secrets, &new)?;
    let _ = delete_next_key(secrets);
    let state = current_state(inner)?;
    if let Some(view) = load(inner)? {
        inner.identity.swap_seen(view.live_devices());
        // Friends are told under the new key; the presence and stats follow `identityChanged`.
        super::outbound::send_publication(inner, &view);
    }
    inner.publish(EngineEvent::IdentityChanged {
        state: state.kind(),
    });
    inner.publish(EngineEvent::DevicesChanged);
    Ok(state)
}

impl LapisEngine {
    /// Replaces the user key by a new one, for a user who lost control of the old (a copy of
    /// the recovery kit, a stolen device). This device is certified under the new key and
    /// the profile and settings are carried over; the other devices lose the identity
    /// (`identity.revoked`) and join again through this one. Friends see the rotation and
    /// accept it. Needs a ready identity; a keychain that refuses writes nothing
    /// (`identity.keychain`). Since 0.1.0-beta.11.
    pub async fn rotate_user_key(&self) -> Result<IdentityState> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, |inner| Ok(rotate(inner)?)).await
        })
        .await
    }
}

/// Finishes a rotation an earlier run left unpromoted, once the engine is assembled. A
/// failure is logged and left for the next merge.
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
