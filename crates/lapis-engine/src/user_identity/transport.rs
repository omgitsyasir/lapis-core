//! The transport ids of this device (`protocol/v1/lapis-identity.md` §5). The friends sidecar
//! reports them (`friend.transportIds`, `friends/inbox.rs`).

use std::sync::Arc;

use lapis_domain::{
    DeviceCertificate, OpKind, TransportId, UserId, certificate_entity, check_transport_ids,
};

use super::api::{own_transport_ids, require_ready, set_op};
use super::codes::IdentityError;
use super::keys::check_issue_size;
use super::transport_ids_key;
use crate::Result;
use crate::engine::Inner;
use crate::sync_effects::blocking;

/// Refuses ids that would put this device's certificate over its size, before anything is
/// written and whether or not there is a certificate yet.
fn check_fits(inner: &Inner, ids: &[TransportId]) -> Result<(), IdentityError> {
    // Every UserID, serial and time of this century has the same length.
    check_issue_size(&DeviceCertificate {
        user_id: UserId::from_public_key(&[0; 32]),
        device_id: inner.device_id.clone(),
        transport_ids: ids.to_vec(),
        issued_at_ms: inner.identity.now_ms(),
        serial: "0".repeat(16),
    })
}

/// Replaces this device's transport ids: at most 8, duplicates removed, sorted. When the set
/// changed and this device is ready, its certificate is issued again (same serial, newer
/// `issuedAtMs`). Returns whether the set changed. Invalid ids, and ids
/// that would put the certificate over `MAX_CERTIFICATE_PAYLOAD_BYTES`, are
/// `identity.invalidTransportIds`.
pub(crate) async fn apply_transport_ids(inner: &Arc<Inner>, ids: Vec<TransportId>) -> Result<bool> {
    let checked = check_transport_ids(&ids)
        .map_err(|error| IdentityError::InvalidTransportIds(error.to_string()))?;
    let _one = inner.identity.lock.lock().await;
    blocking(inner, move |inner| Ok(apply(inner, checked)?)).await
}

fn apply(inner: &Inner, ids: Vec<TransportId>) -> Result<bool, IdentityError> {
    if own_transport_ids(&inner.store)? == ids {
        return Ok(false);
    }
    check_fits(inner, &ids)?;
    inner.store.set_setting(&transport_ids_key(), &ids)?;
    // Not ready: the set waits for the certificate that will name it.
    let Ok(view) = require_ready(inner) else {
        return Ok(true);
    };
    let (Some(key), Some(held)) = (
        view.ready_key(&inner.device_id),
        view.live_certificate(&inner.device_id),
    ) else {
        return Ok(true);
    };
    let issued = inner
        .identity
        .now_ms()
        .max(held.certificate.issued_at_ms + 1);
    let envelope = key.certify(&inner.device_id, ids, &held.certificate.serial, issued)?;
    let entity = certificate_entity(&view.user_id, &inner.device_id);
    inner
        .store
        .write_identity_op(OpKind::DeviceCertificate, &entity, set_op(&envelope)?)?;
    Ok(true)
}
