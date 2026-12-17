//! The friend tokens this user issued and the ones it no longer honours
//! (`protocol/v1/lapis-identity.md` §16). Both are signed ops, read as the newest that verifies.

use std::collections::BTreeSet;

use lapis_domain::{
    FriendField, FriendTokenPayload, KIND_FRIEND_TOKEN, KIND_REVOKED_TOKENS, MAX_REVOKED_TOKENS,
    OpKind, RevokedTokensPayload, SignedEnvelope,
};
use lapis_store::{Store, StoreError};
use serde_json::json;

use super::codes::FriendError;
use super::records::FriendRecord;
use crate::engine::Inner;
use crate::user_documents::signed_read::newest_verifying;
use crate::user_documents::sink::{Audience, Outbound};
use crate::user_identity::IdentityError;
use crate::user_identity::api::set_op;
use crate::user_identity::keys::{new_serial, verify_envelope};
use crate::user_identity::view::IdentityView;

/// How long a transport holds a friend message for a device that is not there.
pub(super) const QUEUE_TTL_SECONDS: u32 = 7 * 24 * 60 * 60;
/// A token older than this is no longer honoured, so it needs no revocation.
const TOKEN_LIFE_MS: i64 = 365 * 24 * 60 * 60 * 1000;

/// The token `token_id` this user's current key signed, with its envelope.
pub(crate) fn load_token(
    store: &Store,
    view: &IdentityView,
    token_id: &str,
) -> Result<Option<(FriendTokenPayload, SignedEnvelope)>, StoreError> {
    let found = newest_verifying(store, OpKind::FriendToken, token_id, |envelope| {
        if envelope.kind != KIND_FRIEND_TOKEN {
            return None;
        }
        let bytes = verify_envelope(envelope, &view.public_key).ok()?;
        let token = FriendTokenPayload::from_payload(&bytes).ok()?;
        let ours = token.issuer == view.user_id && token.token_id == token_id;
        ours.then(|| (token, envelope.clone()))
    })?;
    Ok(found.map(|(token, _)| token))
}

fn verify_revoked(view: &IdentityView, envelope: &SignedEnvelope) -> Option<RevokedTokensPayload> {
    if envelope.kind != KIND_REVOKED_TOKENS {
        return None;
    }
    let bytes = verify_envelope(envelope, &view.public_key).ok()?;
    RevokedTokensPayload::from_payload(&bytes).ok()
}

/// The newest list of revoked tokens, with its envelope.
#[allow(dead_code)] // deferred 0.6.0
pub(crate) fn load_revoked(
    store: &Store,
    view: &IdentityView,
) -> Result<Option<(RevokedTokensPayload, SignedEnvelope)>, StoreError> {
    let entity = view.user_id.as_str();
    let found = newest_verifying(store, OpKind::RevokedTokens, entity, |envelope| {
        verify_revoked(view, envelope).map(|list| (list, envelope.clone()))
    })?;
    Ok(found.map(|(list, _)| list))
}

/// The ids of every list that verifies, oldest first.
pub(super) fn revoked_ids(store: &Store, view: &IdentityView) -> Result<Vec<String>, StoreError> {
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for row in store.identity_op_versions(OpKind::RevokedTokens, view.user_id.as_str())? {
        let list = row
            .value
            .and_then(|v| serde_json::from_value::<SignedEnvelope>(v).ok())
            .and_then(|envelope| verify_revoked(view, &envelope));
        for id in list.into_iter().flat_map(|list| list.ids) {
            if seen.insert(id.clone()) {
                ids.push(id);
            }
        }
    }
    Ok(ids)
}

/// What a list of `ids` holds: without the tokens over a year old, the newest at most.
fn listable(
    inner: &Inner,
    view: &IdentityView,
    ids: Vec<String>,
) -> Result<Vec<String>, FriendError> {
    let now = inner.documents.now_ms();
    let mut kept = Vec::with_capacity(ids.len());
    for id in ids {
        // A token that is not held here stays listed: its age is not known.
        let old = load_token(&inner.store, view, &id)?
            .is_some_and(|(t, _)| now.saturating_sub(t.issued_at_ms) > TOKEN_LIFE_MS);
        if !old {
            kept.push(id);
        }
    }
    let excess = kept.len().saturating_sub(MAX_REVOKED_TOKENS);
    Ok(kept.split_off(excess))
}

/// Writes a new list of `ids` and sends it to the friends.
fn publish(inner: &Inner, view: &IdentityView, ids: Vec<String>) -> Result<(), FriendError> {
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let list = RevokedTokensPayload {
        version: inner.store.next_version()?.to_string(),
        issued_at_ms: inner.documents.now_ms(),
        ids,
    };
    list.check()?;
    let envelope = key.sign_envelope(KIND_REVOKED_TOKENS, &list.to_payload()?)?;
    let entity = view.user_id.as_str();
    inner
        .store
        .write_identity_op(OpKind::RevokedTokens, entity, set_op(&envelope)?)?;
    let out = Outbound::from_envelope(Audience::Friends, &envelope, Some(QUEUE_TTL_SECONDS))?;
    inner.documents.send(out);
    Ok(())
}

/// Publishes a new list with `token_id` in it, without the tokens over a year old, and sends
/// it to the friends.
pub(super) fn revoke(
    inner: &Inner,
    view: &IdentityView,
    token_id: &str,
) -> Result<(), FriendError> {
    let mut ids = revoked_ids(&inner.store, view)?;
    ids.retain(|id| id != token_id);
    ids.push(token_id.to_owned());
    publish(inner, view, listable(inner, view, ids)?)
}

/// The token for the user of `record`: the one held when the current key signed it, else a new
/// one, written and named by the record.
pub(super) fn token_for(
    inner: &Inner,
    view: &IdentityView,
    record: &FriendRecord,
) -> Result<SignedEnvelope, FriendError> {
    if let Some(id) = &record.token_for_them
        && let Some((token, envelope)) = load_token(&inner.store, view, id)?
        && token.holder == record.user_id
    {
        return Ok(envelope);
    }
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    // 128 bits, two serials of 64.
    let token = FriendTokenPayload {
        issuer: view.user_id.clone(),
        holder: record.user_id.clone(),
        token_id: format!("{}{}", new_serial()?, new_serial()?),
        issued_at_ms: inner.documents.now_ms(),
    };
    token.check()?;
    let envelope = key.sign_envelope(KIND_FRIEND_TOKEN, &token.to_payload()?)?;
    let change = set_op(&envelope)?;
    inner
        .store
        .write_identity_op(OpKind::FriendToken, &token.token_id, change)?;
    let reference = json!({ "tokenId": token.token_id });
    inner.store.write_friend_fields(
        &record.user_id,
        &[(FriendField::TokenForThem, Some(reference))],
    )?;
    Ok(envelope)
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tests;
