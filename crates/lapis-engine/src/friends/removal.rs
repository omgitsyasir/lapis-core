//! The local steps of removing, blocking and unblocking. The caller holds `friends.lock` and
//! hands the transports to be forgotten to `depart` after releasing it.

use lapis_domain::{FriendField, FriendState, TransportId, UserId};
use serde_json::json;

use super::claims::{forgettable, own_transports};
use super::codes::FriendError;
use super::contact;
use super::dto::FriendChange;
use super::records::{FriendRecord, load, transports};
use super::tokens::revoke;
use crate::EngineEvent;
use crate::engine::Inner;
use crate::user_documents::peers::forget_peer;
use crate::user_identity::api::require_ready;

/// What to forget for `record`, read before anything of it goes. The transports of a request
/// of theirs are only their claim and are never forgotten; neither is one that another record
/// names, nor one of this device. The one pairing gave is forgotten whoever claims it, unless
/// it is this device's.
fn departing(inner: &Inner, record: &FriendRecord) -> Result<Vec<TransportId>, FriendError> {
    let ids = match record.state {
        FriendState::Incoming => Vec::new(),
        _ => transports(&inner.store, record)?,
    };
    let mut forget = forgettable(inner, ids, &[&record.user_id])?;
    let own = own_transports(inner)?;
    if let Some(id) = record.pair_transport.as_ref()
        && !own.contains(id)
        && !forget.contains(id)
    {
        forget.push(id.clone());
    }
    Ok(forget)
}

/// Every transport the user of `record` is known by, with those to be forgotten.
fn named(
    inner: &Inner,
    record: &FriendRecord,
    forget: &[TransportId],
) -> Result<Vec<TransportId>, FriendError> {
    let mut ids = transports(&inner.store, record)?;
    ids.extend_from_slice(forget);
    Ok(ids)
}

/// Drops the cache and what is known of `user`'s being online; `ids` are their transports
/// when those are not theirs any more.
pub(super) fn forget(
    inner: &Inner,
    user: &UserId,
    ids: Vec<TransportId>,
    change: FriendChange,
) -> Result<(), FriendError> {
    contact::purge(inner, user, ids);
    forget_peer(inner, user)?;
    inner.publish(EngineEvent::FriendChanged {
        user_id: user.clone(),
        state: change,
    });
    Ok(())
}

fn parse(user_id: &str) -> Result<UserId, FriendError> {
    UserId::parse(user_id).map_err(|_| FriendError::Unknown)
}

/// The record of `user_id`, which must exist.
pub(super) fn existing(inner: &Inner, user_id: &str) -> Result<FriendRecord, FriendError> {
    load(&inner.store, &parse(user_id)?)?.ok_or(FriendError::Unknown)
}

/// Removes a friend or a request, locally and at once: their token is revoked, the record and
/// the cache go, and every `hello` of theirs issued until now is stale. Returns what the
/// transport is to forget.
pub(super) fn remove(inner: &Inner, user_id: &str) -> Result<Vec<TransportId>, FriendError> {
    let view = require_ready(inner)?;
    let record = existing(inner, user_id)?;
    if record.state == FriendState::Blocked {
        return Err(FriendError::Blocked);
    }
    let user = &record.user_id;
    let forget = departing(inner, &record)?;
    let known = named(inner, &record, &forget)?;
    if let Some(token_id) = &record.token_for_them {
        revoke(inner, &view, token_id)?;
    }
    let fields = inner.store.friend_fields(user)?;
    let newest = inner.friends.hellos.newest(user, &fields);
    let stale = newest.max(Some(inner.documents.now_ms()));
    let change = [(FriendField::HelloAtMs, stale.map(|ms| json!(ms)))];
    inner.store.write_friend_fields(user, &change)?;
    inner.store.remove_friend_record(user)?;
    self::forget(inner, user, known, FriendChange::None)?;
    Ok(forget)
}

/// Blocks any other user, known or not; nothing is sent to them. Returns what the transport is
/// to forget: nothing when the user is blocked already.
pub(super) fn block(inner: &Inner, user_id: &str) -> Result<Vec<TransportId>, FriendError> {
    let view = require_ready(inner)?;
    let user = parse(user_id)?;
    if user == view.user_id {
        return Err(FriendError::Unknown);
    }
    let record = load(&inner.store, &user)?;
    let held = record.as_ref();
    if held.is_some_and(|r| r.state == FriendState::Blocked) {
        return Ok(Vec::new());
    }
    let (forget, known) = match held {
        Some(record) => {
            let forget = departing(inner, record)?;
            let known = named(inner, record, &forget)?;
            (forget, known)
        }
        None => (Vec::new(), Vec::new()),
    };
    if let Some(token_id) = held.and_then(|r| r.token_for_them.as_deref()) {
        revoke(inner, &view, token_id)?;
    }
    let mut changes = vec![
        (FriendField::Blocked, Some(json!(true))),
        (FriendField::State, None),
        (FriendField::TokenForThem, None),
        (FriendField::TokenFromThem, None),
    ];
    if held.is_none() {
        let now = json!(inner.documents.now_ms());
        changes.push((FriendField::AddedAtMs, Some(now)));
    }
    inner.store.write_friend_fields(&user, &changes)?;
    self::forget(inner, &user, known, FriendChange::Blocked)?;
    Ok(forget)
}

/// Deletes the record of a blocked user; anyone else's is left as it is.
pub(super) fn unblock(inner: &Inner, user_id: &str) -> Result<(), FriendError> {
    require_ready(inner)?;
    let record = existing(inner, user_id)?;
    if record.state == FriendState::Blocked {
        inner.store.unblock_friend(&record.user_id)?;
        inner.friends.hellos.forget(&record.user_id);
        // The block dropped their transports already.
        forget(inner, &record.user_id, Vec::new(), FriendChange::None)?;
    }
    Ok(())
}
