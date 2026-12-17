//! Which user and device a transport belongs to (`protocol/v1/lapis-identity.md` §16.7): the
//! own live certificates first, then the certificates the friends' `hello` brought. Nothing
//! unverified counts.

use lapis_domain::{DeviceCertificate, TransportId, UserId};

use super::codes::FriendError;
use super::records::{certificates, load_all};
use crate::engine::Inner;
use crate::user_documents::peers::Peer;
use crate::user_identity::api::require_ready;

fn peer(user_id: UserId, certificate: &DeviceCertificate) -> Peer {
    Peer {
        user_id: Some(user_id),
        device_id: Some(certificate.device_id.clone()),
    }
}

/// Who `via` is; an unknown transport is nobody. Should two users claim it, the one who
/// signed the message is taken, so that no friend can pass for the carrier of another's.
pub(super) fn peer_of(
    inner: &Inner,
    via: &TransportId,
    signer: Option<&UserId>,
) -> Result<Peer, FriendError> {
    let view = require_ready(inner)?;
    let named = |c: &DeviceCertificate| c.transport_ids.contains(via);
    if let Some(own) = view.live().find(|held| named(&held.certificate)) {
        return Ok(peer(view.user_id.clone(), &own.certificate));
    }
    let records = load_all(&inner.store)?;
    let mut claims = Vec::new();
    for record in &records {
        let listed = certificates(&inner.store, record)?.into_iter().find(&named);
        claims.extend(listed.map(|c| peer(record.user_id.clone(), &c)));
    }
    let signed = claims.iter().position(|p| p.user_id.as_ref() == signer);
    let at = signed.unwrap_or(0);
    Ok(claims.into_iter().nth(at).unwrap_or_default())
}
