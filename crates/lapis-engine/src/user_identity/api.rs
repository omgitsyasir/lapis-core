//! The identity calls of [`LapisEngine`] (`docs/reference/engine/identity.md`).

use lapis_domain::{OpChange, OpKind, certificate_entity};
use lapis_store::{Store, StoreError};
use serde::Serialize;

use super::codes::IdentityError;
use super::dto::IdentityState;
use super::key_entry::{has_records, records_name};
use super::keys::{UserKey, delete_user_key, load_user_key, new_serial};
use super::view::IdentityView;
use super::{note_skipped, transport_ids_key};
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::{EngineEvent, LapisEngine, Result};

pub(crate) fn set_op<T: Serialize>(value: &T) -> Result<OpChange, IdentityError> {
    let value = serde_json::to_value(value).map_err(StoreError::from)?;
    Ok(OpChange::Set(value))
}

/// The view with its skipped ops noted in the log.
pub(crate) fn load(inner: &Inner) -> Result<Option<IdentityView>, IdentityError> {
    let view = IdentityView::load(&inner.store, &*inner.identity.secrets)?;
    if let Some(view) = &view {
        note_skipped(inner, view.skipped);
    }
    Ok(view)
}

/// The view of a device that can act as the user: it holds the key and a live certificate.
/// Else `identity.none`.
pub(crate) fn require_ready(inner: &Inner) -> Result<IdentityView, IdentityError> {
    let view = load(inner)?.ok_or(IdentityError::None)?;
    match view.ready_key(&inner.device_id) {
        Some(_) => Ok(view),
        None => Err(IdentityError::None),
    }
}

pub(crate) fn current_state(inner: &Inner) -> Result<IdentityState, IdentityError> {
    Ok(match load(inner)? {
        Some(view) => view.state(&inner.device_id),
        None => IdentityState::None,
    })
}

/// The transport ids this device's certificate names.
pub(crate) fn own_transport_ids(
    store: &Store,
) -> Result<Vec<lapis_domain::TransportId>, IdentityError> {
    Ok(store.setting(&transport_ids_key())?.unwrap_or_default())
}

/// Writes the key's `userKey` op and this device's certificate in one write, after the key is
/// in the keychain. A write that fails takes a `fresh` key out again, never one that was there.
fn install(inner: &Inner, key: &UserKey, fresh: bool) -> Result<IdentityState, IdentityError> {
    let secrets = &*inner.identity.secrets;
    super::keys::store_user_key(secrets, key)?;
    if let Err(error) = write_first(inner, key) {
        if fresh {
            // The key was ours a moment ago; a keychain that refuses now is beyond saving.
            let _ = delete_user_key(secrets);
        }
        return Err(error);
    }
    let state = current_state(inner)?;
    inner.publish(EngineEvent::IdentityChanged {
        state: state.kind(),
    });
    inner.publish(EngineEvent::DevicesChanged);
    Ok(state)
}

fn write_first(inner: &Inner, key: &UserKey) -> Result<(), IdentityError> {
    let now = inner.identity.now_ms();
    let ids = own_transport_ids(&inner.store)?;
    let serial = new_serial()?;
    let certificate = key.certify(&inner.device_id, ids, &serial, now)?;
    let user_id = key.user_id();
    let ops = vec![
        (
            OpKind::UserKey,
            user_id.to_string(),
            set_op(&key.record(now))?,
        ),
        (
            OpKind::DeviceCertificate,
            certificate_entity(&user_id, &inner.device_id),
            set_op(&certificate)?,
        ),
    ];
    inner.store.write_identity_ops(ops)?;
    Ok(())
}

/// A new identity, or, where records of one are here already, that one again: its key is
/// never replaced by another.
fn create(inner: &Inner) -> Result<IdentityState, IdentityError> {
    let held = load(inner)?;
    if held.is_some_and(|view| view.ready_key(&inner.device_id).is_some()) {
        return Err(IdentityError::Exists);
    }
    if !has_records(&inner.store)? {
        return install(inner, &UserKey::generate()?, true);
    }
    let key = load_user_key(&*inner.identity.secrets)?.ok_or(IdentityError::KeyMissing)?;
    if !records_name(&inner.store, &key.user_id())? {
        return Err(IdentityError::KeyMissing);
    }
    install(inner, &key, false)
}

impl LapisEngine {
    /// Whether this device has a user identity, and which. Reads only what is there: it
    /// creates nothing and touches the keychain only when an identity is recorded.
    pub async fn identity(&self) -> Result<IdentityState> {
        self.blocking(|inner| Ok(current_state(inner)?)).await
    }

    /// Makes a user identity on this device: a new key, kept in the keychain, and this
    /// device's certificate. `identity.exists` when this device is ready already;
    /// `identity.keyMissing` when an identity is recorded here and its key is gone;
    /// `identity.keychain` when the key can't be kept (nothing is written then).
    pub async fn create_identity(&self) -> Result<IdentityState> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, |inner| Ok(create(inner)?)).await
        })
        .await
    }
}
