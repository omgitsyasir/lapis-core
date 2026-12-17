//! Which of a departed user's transports may be forgotten: never one of an own device, and
//! never one that a friend or a request of ours names. A request of theirs and a blocked
//! record name what they like and protect nothing.

use lapis_domain::{
    DeviceCertificate, FriendField, FriendState, OpKind, SignedEnvelope, TransportId, UserId,
    effective_friend_state,
};

use super::codes::FriendError;
use crate::engine::Inner;
use crate::user_identity::api::own_transport_ids;

/// The transports a certificate envelope names. Not verified.
fn named(envelope: &SignedEnvelope) -> Vec<TransportId> {
    let bytes = envelope.payload_bytes().ok();
    let certificate = bytes.and_then(|b| serde_json::from_slice::<DeviceCertificate>(&b).ok());
    certificate.map(|c| c.transport_ids).unwrap_or_default()
}

/// Every transport of this user's own devices: those of this device and those named by any
/// certificate in the log, revoked or replaced ones included. Not verified: leaving one more
/// out of what is forgotten is the safe side.
pub(super) fn own_transports(inner: &Inner) -> Result<Vec<TransportId>, FriendError> {
    let mut own = own_transport_ids(&inner.store)?;
    for row in inner
        .store
        .identity_all_versions(OpKind::DeviceCertificate)?
    {
        let envelope = row
            .value
            .and_then(|v| serde_json::from_value::<SignedEnvelope>(v).ok());
        own.extend(envelope.iter().flat_map(named));
    }
    Ok(own)
}

/// Every transport a `friend` or `outgoing` record of another user than those in `but`
/// names, by its certificate or its pairing. Not verified, for the same
/// reason.
pub(super) fn others_transports(
    inner: &Inner,
    but: &[&UserId],
) -> Result<Vec<TransportId>, FriendError> {
    let mut found = Vec::new();
    for (user, mut fields) in inner.store.friend_records()? {
        let stands = effective_friend_state(&fields);
        let counts = matches!(stands, Some(FriendState::Friend | FriendState::Outgoing));
        if !counts || but.contains(&&user) {
            continue;
        }
        let certificate = fields
            .remove(&FriendField::Certificate)
            .and_then(|value| serde_json::from_value::<SignedEnvelope>(value).ok());
        found.extend(certificate.iter().flat_map(named));
        let paired = fields.remove(&FriendField::PairTransport);
        found.extend(paired.and_then(|v| serde_json::from_value::<TransportId>(v).ok()));
    }
    Ok(found)
}

/// Those of `ids` that may be forgotten: none of an own device or of another record.
pub(super) fn forgettable(
    inner: &Inner,
    ids: Vec<TransportId>,
    but: &[&UserId],
) -> Result<Vec<TransportId>, FriendError> {
    let mut kept = own_transports(inner)?;
    kept.extend(others_transports(inner, but)?);
    let mut forget: Vec<TransportId> = Vec::new();
    for id in ids {
        if !kept.contains(&id) && !forget.contains(&id) {
            forget.push(id);
        }
    }
    Ok(forget)
}
