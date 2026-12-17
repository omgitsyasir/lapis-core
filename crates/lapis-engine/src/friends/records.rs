//! A friend record folded from its stored fields, and the device its certificate names.

use lapis_domain::{
    DeviceCertificate, FriendField, FriendState, KIND_DEVICE_CERTIFICATE, SignedEnvelope, TokenRef,
    TransportId, UserId, base64url_decode, effective_friend_state,
};
use lapis_store::{FriendFields, Store, StoreError};
use serde_json::Value;

use crate::user_identity::keys::verify_envelope;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FriendRecord {
    pub user_id: UserId,
    pub state: FriendState,
    pub nickname: Option<String>,
    pub added_at_ms: i64,
    /// The certificate of the device that sent their newest accepted `hello`.
    pub certificate: Option<SignedEnvelope>,
    /// Their user key, when it hashes to `user_id`.
    pub public_key: Option<[u8; 32]>,
    /// The transport pairing gave, for a request of ours.
    pub pair_transport: Option<TransportId>,
    /// The id of the token we issued to them.
    pub token_for_them: Option<String>,
    #[allow(dead_code)] // The relay requests use it.
    pub token_from_them: Option<SignedEnvelope>,
}

/// `None` without `blocked` or a `state`: fields alone are not a record.
pub(super) fn from_fields(user_id: UserId, mut fields: FriendFields) -> Option<FriendRecord> {
    let state = effective_friend_state(&fields)?;
    let mut envelope = |field| {
        let value = fields.remove(&field)?;
        serde_json::from_value::<SignedEnvelope>(value).ok()
    };
    let certificate = envelope(FriendField::Certificate);
    let token_from_them = envelope(FriendField::TokenFromThem);
    let public_key = fields
        .get(&FriendField::PublicKey)
        .filter(|value| FriendField::PublicKey.check_for(&user_id, value).is_ok())
        .and_then(Value::as_str)
        .and_then(|text| base64url_decode(text).ok())
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok());
    let pair_transport = fields
        .get(&FriendField::PairTransport)
        .and_then(|v| serde_json::from_value::<TransportId>(v.clone()).ok());
    let nickname = fields.get(&FriendField::Nickname).and_then(Value::as_str);
    let token = fields.get(&FriendField::TokenForThem).cloned();
    Some(FriendRecord {
        user_id,
        state,
        nickname: nickname.map(str::to_owned),
        added_at_ms: fields
            .get(&FriendField::AddedAtMs)
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        certificate,
        public_key,
        pair_transport,
        token_for_them: token
            .and_then(|v| serde_json::from_value::<TokenRef>(v).ok())
            .map(|t| t.token_id),
        token_from_them,
    })
}

pub(crate) fn load(store: &Store, user: &UserId) -> Result<Option<FriendRecord>, StoreError> {
    Ok(from_fields(user.clone(), store.friend_fields(user)?))
}

pub(crate) fn load_all(store: &Store) -> Result<Vec<FriendRecord>, StoreError> {
    let records = store.friend_records()?;
    Ok(records
        .into_iter()
        .filter_map(|(user, fields)| from_fields(user, fields))
        .collect())
}

pub(crate) fn state_of(store: &Store, user: &UserId) -> Result<Option<FriendState>, StoreError> {
    Ok(load(store, user)?.map(|record| record.state))
}

/// The key that verifies what the user signed: the registered peer's, else the record's.
pub(crate) fn key_of(store: &Store, record: &FriendRecord) -> Result<Option<[u8; 32]>, StoreError> {
    Ok(store.peer_key(&record.user_id)?.or(record.public_key))
}

/// A certificate of this user that verifies.
pub(crate) fn certificate_of(
    envelope: &SignedEnvelope,
    user: &UserId,
    key: &[u8; 32],
) -> Option<DeviceCertificate> {
    let bytes = verify_envelope(envelope, key).ok()?;
    let certificate = DeviceCertificate::from_payload(&bytes).ok()?;
    (envelope.kind == KIND_DEVICE_CERTIFICATE && certificate.user_id == *user)
        .then_some(certificate)
}

/// The certificate their newest accepted `hello` brought: one, as one install is one
/// identity. Nothing unverified counts.
pub(crate) fn certificates(
    store: &Store,
    record: &FriendRecord,
) -> Result<Vec<DeviceCertificate>, StoreError> {
    let Some(key) = key_of(store, record)? else {
        return Ok(Vec::new());
    };
    let held = record.certificate.as_ref();
    let own = held.and_then(|envelope| certificate_of(envelope, &record.user_id, &key));
    Ok(own.into_iter().collect())
}

/// Every transport of the user's devices, without duplicates; when no certificate names one,
/// the transport pairing gave.
pub(crate) fn transports(
    store: &Store,
    record: &FriendRecord,
) -> Result<Vec<TransportId>, StoreError> {
    let mut found: Vec<TransportId> = Vec::new();
    for id in certificates(store, record)?
        .into_iter()
        .flat_map(|c| c.transport_ids)
    {
        if !found.contains(&id) {
            found.push(id);
        }
    }
    if found.is_empty() {
        found.extend(record.pair_transport.clone());
    }
    Ok(found)
}

#[cfg(test)]
#[path = "records_tests.rs"]
mod tests;
