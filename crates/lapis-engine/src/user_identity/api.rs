//! The identity calls of [`LapisEngine`] (`docs/reference/engine/identity.md`).

use lapis_domain::{
    OpChange, OpKind, certificate_entity, kit_from_input, kit_to_text, revocation_entity,
};
use lapis_store::{Store, StoreError};
use serde::Serialize;
use zeroize::Zeroizing;

use super::codes::IdentityError;
use super::dto::{IdentityState, RecoveryKitDto};
use super::keys::{UserKey, delete_user_key, new_serial};
use super::kit::{MIN_PASSPHRASE_CHARS, open_kit, seal_kit};
use super::random::random_bytes;
use super::view::IdentityView;
use super::{is_revoked, note_conflicts, note_skipped, revoked_key, transport_ids_key};
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::{EngineEvent, LapisEngine, Result};

pub(crate) fn set_op<T: Serialize>(value: &T) -> Result<OpChange, IdentityError> {
    let value = serde_json::to_value(value).map_err(StoreError::from)?;
    Ok(OpChange::Set(value))
}

/// The view with its skipped ops and competing identities noted in the log.
pub(crate) fn load(inner: &Inner) -> Result<Option<IdentityView>, IdentityError> {
    let view = IdentityView::load(&inner.store, &*inner.identity.secrets)?;
    if let Some(view) = &view {
        note_skipped(inner, view.skipped);
        note_conflicts(inner, &view.conflicts);
    }
    Ok(view)
}

/// Whether this device can act as the user: it holds the key and a live certificate.
pub(crate) fn is_ready(inner: &Inner) -> Result<bool, IdentityError> {
    let view = load(inner)?;
    Ok(view.is_some_and(|view| view.ready_key(&inner.device_id).is_some()))
}

/// The view of a device that can act as the user: not revoked, holding the key and a live
/// certificate. Else `identity.revoked` or `identity.none`.
pub(crate) fn require_ready(inner: &Inner) -> Result<IdentityView, IdentityError> {
    if is_revoked(&inner.store)? {
        return Err(IdentityError::Revoked);
    }
    let view = load(inner)?.ok_or(IdentityError::None)?;
    match view.ready_key(&inner.device_id) {
        Some(_) => Ok(view),
        None => Err(IdentityError::None),
    }
}

pub(crate) fn current_state(inner: &Inner) -> Result<IdentityState, IdentityError> {
    if is_revoked(&inner.store)? {
        return Ok(IdentityState::None);
    }
    match load(inner)? {
        Some(view) => view.state(&inner.store, &inner.device_id),
        None => Ok(IdentityState::None),
    }
}

/// The transport ids this device's certificate names.
pub(crate) fn own_transport_ids(
    store: &Store,
) -> Result<Vec<lapis_domain::TransportId>, IdentityError> {
    Ok(store.setting(&transport_ids_key())?.unwrap_or_default())
}

/// Writes the key's `userKey` op and this device's first certificate in one write, after the
/// key is in the keychain; a write that fails takes the key out again.
fn install(
    inner: &Inner,
    key: &UserKey,
    created_at_ms: i64,
) -> Result<IdentityState, IdentityError> {
    let secrets = &*inner.identity.secrets;
    super::keys::store_user_key(secrets, key)?;
    let written = write_first(inner, key, created_at_ms).and_then(|()| {
        // Clearing the marker last: a failed write leaves it as it was.
        inner.store.remove_setting(&revoked_key())?;
        Ok(())
    });
    if let Err(error) = written {
        // The key was ours a moment ago; a keychain that refuses now is beyond saving.
        let _ = delete_user_key(secrets);
        return Err(error);
    }
    let state = current_state(inner)?;
    if let Some(view) = load(inner)? {
        inner.identity.swap_seen(view.live_devices());
    }
    inner.publish(EngineEvent::IdentityChanged {
        state: state.kind(),
    });
    inner.publish(EngineEvent::DevicesChanged);
    Ok(state)
}

fn write_first(inner: &Inner, key: &UserKey, created_at_ms: i64) -> Result<(), IdentityError> {
    let now = inner.identity.now_ms();
    let ids = own_transport_ids(&inner.store)?;
    let serial = new_serial()?;
    let certificate = key.certify(&inner.device_id, ids, &serial, now)?;
    let user_id = key.user_id();
    let ops = vec![
        (
            OpKind::UserKey,
            user_id.to_string(),
            set_op(&key.record(created_at_ms))?,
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

fn create(inner: &Inner) -> Result<IdentityState, IdentityError> {
    let held = load(inner)?;
    if held.is_some_and(|view| view.ready_key(&inner.device_id).is_some()) {
        return Err(IdentityError::Exists);
    }
    let key = UserKey::generate()?;
    install(inner, &key, inner.identity.now_ms())
}

fn restore(inner: &Inner, kit: &str, passphrase: &str) -> Result<IdentityState, IdentityError> {
    let held = load(inner)?;
    if held.is_some_and(|view| view.ready_key(&inner.device_id).is_some()) {
        return Err(IdentityError::Exists);
    }
    let bytes = kit_from_input(kit).map_err(|_| IdentityError::BadKit)?;
    let (secret, created_at_ms) = open_kit(&bytes, passphrase)?;
    install(inner, &UserKey::from_secret(&secret), created_at_ms)
}

fn export(inner: &Inner, passphrase: &str) -> Result<RecoveryKitDto, IdentityError> {
    let view = require_ready(inner)?;
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(IdentityError::WeakPassphrase);
    }
    let (salt, nonce) = (random_bytes::<16>()?, random_bytes::<24>()?);
    let secret = key.secret();
    let kit = seal_kit(
        &secret,
        view.created_at_ms,
        passphrase,
        inner.identity.kdf,
        salt,
        nonce,
    )?;
    Ok(RecoveryKitDto {
        text: kit_to_text(&kit),
        bytes: kit,
    })
}

fn revoke(inner: &Inner, device_id: &str) -> Result<(), IdentityError> {
    let view = require_ready(inner)?;
    if device_id == inner.device_id {
        return Err(IdentityError::Engine(StoreError::ThisDevice.into()));
    }
    let Some(held) = view.live_certificate(device_id) else {
        return Ok(());
    };
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let serial = held.certificate.serial.clone();
    let envelope = key.revoke(device_id, &serial, inner.identity.now_ms())?;
    let entity = revocation_entity(&view.user_id, &serial);
    inner
        .store
        .write_identity_op(OpKind::DeviceRevocation, &entity, set_op(&envelope)?)?;
    if let Some(view) = load(inner)? {
        inner.identity.swap_seen(view.live_devices());
    }
    inner.publish(EngineEvent::DeviceRevoked {
        device_id: device_id.to_owned(),
    });
    inner.publish(EngineEvent::DevicesChanged);
    Ok(())
}

impl LapisEngine {
    /// Whether this device has a user identity, and which. Reads only what is there: it
    /// creates nothing and touches the keychain only when an identity is recorded.
    pub async fn identity(&self) -> Result<IdentityState> {
        self.blocking(|inner| Ok(current_state(inner)?)).await
    }

    /// Makes a user identity on this device: a new key, kept in the keychain, and this
    /// device's certificate. `identity.exists` when this device is ready already;
    /// `identity.keychain` when the key can't be kept (nothing is written then).
    pub async fn create_identity(&self) -> Result<IdentityState> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, |inner| Ok(create(inner)?)).await
        })
        .await
    }

    /// Restores the identity from a recovery kit (its text form or base64url bytes) and its
    /// passphrase, and certifies this device. A wrong passphrase and a damaged kit are both
    /// `identity.badKit`.
    pub async fn restore_identity(&self, kit: String, passphrase: String) -> Result<IdentityState> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            let passphrase = Zeroizing::new(passphrase);
            blocking(&inner, move |inner| Ok(restore(inner, &kit, &passphrase)?)).await
        })
        .await
    }

    /// A recovery kit for the identity, sealed with `passphrase` (at least 12 characters).
    /// The engine keeps nothing of it.
    pub async fn export_recovery_kit(&self, passphrase: String) -> Result<RecoveryKitDto> {
        let passphrase = Zeroizing::new(passphrase);
        self.blocking(move |inner| Ok(export(inner, &passphrase)?))
            .await
    }

    /// Revokes the certificate of another device. Revoking this device is `sync.thisDevice`;
    /// a device with no live certificate is left as it is.
    pub async fn revoke_device(&self, device_id: &str) -> Result<()> {
        let device_id = device_id.to_owned();
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| Ok(revoke(inner, &device_id)?)).await
        })
        .await
    }
}
