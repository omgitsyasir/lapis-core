//! The records of this user's invites.

use lapis_domain::{
    InviteRecordPayload, InviteState, KIND_INVITE, OpChange, OpKind, SignedEnvelope,
    effective_invite,
};
use lapis_store::{Store, StoreError};

use super::codes::FriendError;
use crate::engine::Inner;
use crate::user_identity::IdentityError;
use crate::user_identity::api::set_op;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::view::IdentityView;

/// The version of invite `invite_id` that counts among those that verify: a used or cancelled
/// one beats any open one.
pub(crate) fn load_invite(
    store: &Store,
    view: &IdentityView,
    invite_id: &str,
) -> Result<Option<InviteRecordPayload>, StoreError> {
    let versions = store.identity_op_versions(OpKind::Invite, invite_id)?;
    let verified: Vec<InviteRecordPayload> = versions
        .into_iter()
        .filter_map(|row| serde_json::from_value::<SignedEnvelope>(row.value?).ok())
        .filter(|envelope| envelope.kind == KIND_INVITE)
        .filter_map(|envelope| verify_envelope(&envelope, &view.public_key).ok())
        .filter_map(|bytes| InviteRecordPayload::from_payload(&bytes).ok())
        .filter(|record| record.invite_id == invite_id)
        .collect();
    Ok(effective_invite(&verified).cloned())
}

/// Every invite still open at `now_ms`, oldest first.
pub(super) fn open_invites(
    store: &Store,
    view: &IdentityView,
    now_ms: i64,
) -> Result<Vec<InviteRecordPayload>, StoreError> {
    let mut open = Vec::new();
    for row in store.identity_ops(OpKind::Invite)? {
        let invite = load_invite(store, view, &row.entity)?;
        open.extend(invite.filter(|invite| invite.is_open(now_ms)));
    }
    open.sort_by(|a, b| (a.created_at_ms, &a.invite_id).cmp(&(b.created_at_ms, &b.invite_id)));
    Ok(open)
}

/// The open invite `secret` belongs to.
pub(super) fn open_by_secret(
    store: &Store,
    view: &IdentityView,
    secret: &str,
    now_ms: i64,
) -> Result<Option<InviteRecordPayload>, StoreError> {
    let open = open_invites(store, view, now_ms)?;
    Ok(open
        .into_iter()
        .find(|invite| invite.matches_secret(secret)))
}

/// The op that records `invite` as a new signed version in `state`.
pub(super) fn invite_op(
    inner: &Inner,
    view: &IdentityView,
    mut invite: InviteRecordPayload,
    state: InviteState,
) -> Result<(OpKind, String, OpChange), FriendError> {
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    invite.version = inner.store.next_version()?.to_string();
    invite.state = state;
    invite.check()?;
    let envelope = key.sign_envelope(KIND_INVITE, &invite.to_payload()?)?;
    Ok((OpKind::Invite, invite.invite_id, set_op(&envelope)?))
}

/// Writes `invite` as a new signed version in `state`.
pub(super) fn write_invite(
    inner: &Inner,
    view: &IdentityView,
    invite: InviteRecordPayload,
    state: InviteState,
) -> Result<(), FriendError> {
    let (kind, entity, change) = invite_op(inner, view, invite, state)?;
    inner.store.write_identity_op(kind, &entity, change)?;
    Ok(())
}
