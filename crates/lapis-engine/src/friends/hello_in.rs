//! A `hello` that arrived: what it must prove and what becomes of the record
//! (`protocol/v1/lapis-identity.md` §16.3). The caller holds `friends.lock`.

use lapis_domain::{
    DiagnosticLevel, DiagnosticSource, FriendField, FriendState, HelloPayload, InviteState,
    KIND_HELLO, MAX_CERTIFICATE_PAYLOAD_BYTES, SignedEnvelope, TransportId, UserId,
    base64url_encode,
};
use lapis_store::FriendFields;
use serde_json::json;

use super::codes::{FriendError, TOO_MANY_REQUESTS};
use super::dto::FriendChange;
use super::hello::{self, Greeting};
use super::invites::{invite_op, open_by_secret};
use super::records::{certificate_of, load, load_all};
use crate::EngineEvent;
use crate::engine::Inner;
use crate::user_documents::cached_profile;
use crate::user_documents::peers::register_peer;
use crate::user_identity::api::require_ready;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::view::IdentityView;

/// The most requests of others kept at once.
pub(super) const MAX_INCOMING: usize = 50;

/// The payload and the key of a `hello` that proves what it must. `via` is the transport it
/// came over, when known.
fn proven(
    inner: &Inner,
    view: &IdentityView,
    envelope: &SignedEnvelope,
    via: Option<&TransportId>,
) -> Option<(HelloPayload, [u8; 32])> {
    let user = &envelope.user_id;
    let hello = HelloPayload::from_payload(&envelope.payload_bytes().ok()?).ok()?;
    let key = hello.public_key_bytes().ok()?;
    if envelope.kind != KIND_HELLO {
        return None;
    }
    verify_envelope(envelope, &key).ok()?;
    hello.check_signer(user).ok()?;
    verify_envelope(&hello.token, &key).ok()?;
    let size = hello.certificate.payload_bytes().ok()?.len();
    if size > MAX_CERTIFICATE_PAYLOAD_BYTES {
        return None;
    }
    certificate_of(&hello.certificate, user, &key)?;
    if hello.to != view.user_id || hello.check_time(inner.documents.now_ms()).is_err() {
        return None;
    }
    if via.is_some_and(|transport| hello.check_transport(transport).is_err()) {
        return None;
    }
    Some((hello, key))
}

fn too_many(inner: &Inner) -> Result<bool, FriendError> {
    let records = load_all(&inner.store)?;
    let waiting = records.iter().filter(|r| r.state == FriendState::Incoming);
    if waiting.count() < MAX_INCOMING {
        return Ok(false);
    }
    let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
    let message = FriendError::TooManyRequests.to_string();
    let entry = crate::diagnostics::entry(level, source, TOO_MANY_REQUESTS, message, None);
    inner.log.write(vec![entry]);
    Ok(true)
}

fn publish(inner: &Inner, user: &UserId, held: Option<FriendState>, state: FriendState) {
    inner.publish(EngineEvent::FriendChanged {
        user_id: user.clone(),
        state: FriendChange::from(state),
    });
    if held.is_none() && state == FriendState::Incoming {
        let profile = cached_profile(inner, user).ok().flatten();
        inner.publish(EngineEvent::FriendRequestReceived {
            user_id: user.clone(),
            display_name: profile.map(|p| p.display_name),
        });
    }
}

/// Whether nothing of this `hello` is heard unless it answers an open invite of ours: a
/// `hello` as new was taken before.
fn ignored(inner: &Inner, fields: &FriendFields, user: &UserId, hello: &HelloPayload) -> bool {
    inner
        .friends
        .hellos
        .newest(user, fields)
        .is_some_and(|newest| hello.issued_at_ms <= newest)
}

/// What a `friend` or a new request is answered with.
fn answer(
    inner: &Inner,
    view: &IdentityView,
    user: &UserId,
    reply: bool,
    asked: bool,
) -> Result<(), FriendError> {
    if reply {
        let greeting = Greeting {
            publication: true,
            ..Greeting::default()
        };
        return hello::send(inner, view, user, greeting);
    }
    if asked {
        // Their answer to our request proves the transport: what was kept back follows.
        hello::follow(inner, user, &[]);
    }
    Ok(())
}

/// Takes in a `hello`; `false` when it was dropped, and nothing is written then.
pub(super) fn take(
    inner: &Inner,
    envelope: &SignedEnvelope,
    via: Option<&TransportId>,
) -> Result<bool, FriendError> {
    let view = require_ready(inner)?;
    let user = &envelope.user_id;
    let record = load(&inner.store, user)?;
    let held = record.as_ref().map(|r| r.state);
    if *user == view.user_id || held == Some(FriendState::Blocked) {
        return Ok(false);
    }
    let Some((hello, key)) = proven(inner, &view, envelope, via) else {
        return Ok(false);
    };
    let now = inner.documents.now_ms();
    // A secret that is used, cancelled, expired or unknown counts as none.
    let invite = match hello.invite_secret.as_deref() {
        Some(secret) => open_by_secret(&inner.store, &view, secret, now)?,
        None => None,
    };
    let fields = inner.store.friend_fields(user)?;
    if invite.is_none() && ignored(inner, &fields, user, &hello) {
        return Ok(false);
    }
    let ours = matches!(held, Some(FriendState::Outgoing | FriendState::Friend));
    let state = if invite.is_some() || ours {
        FriendState::Friend
    } else {
        FriendState::Incoming
    };
    if held.is_none() && state == FriendState::Incoming && too_many(inner)? {
        return Ok(false);
    }
    let answers_invite = invite.is_some();
    let moved = held != Some(state);
    let missing = record
        .as_ref()
        .is_none_or(|r| r.certificate.is_none() || r.token_from_them.is_none());
    // A request keeps what its first `hello` brought; a friend's record is refreshed at most
    // once in a while.
    let due = answers_invite
        || moved
        || (state == FriendState::Friend
            && (missing || inner.friends.hellos.refresh_due(user, now)));
    let changed =
        due && (moved || record.and_then(|r| r.certificate).as_ref() != Some(&hello.certificate));
    if due {
        let mut fields = vec![
            (FriendField::PublicKey, Some(json!(base64url_encode(&key)))),
            (FriendField::Certificate, Some(json!(hello.certificate))),
            (FriendField::TokenFromThem, Some(json!(hello.token))),
            (FriendField::State, Some(json!(state))),
            (FriendField::HelloAtMs, Some(json!(hello.issued_at_ms))),
        ];
        if moved || answers_invite {
            fields.push((FriendField::AddedAtMs, Some(json!(now))));
        }
        let used = invite
            .map(|invite| invite_op(inner, &view, invite, InviteState::Used))
            .transpose()?;
        // A record that moved since it was read (a removal or a block that landed) is left
        // alone.
        if !inner
            .store
            .write_friend_fields_if(user, held, &fields, used)?
        {
            return Ok(false);
        }
    }
    let refreshed = due.then_some(now);
    inner
        .friends
        .hellos
        .took(user, hello.issued_at_ms, refreshed);
    if !due && state == FriendState::Incoming {
        return Ok(false);
    }
    register_peer(inner, user, &key)?;
    if changed {
        publish(inner, user, held, state);
    }
    // A stranger's request is not answered until this user accepts it.
    if state == FriendState::Friend {
        let reply = answers_invite || hello.wants_reply;
        let asked = held == Some(FriendState::Outgoing);
        hello::report(inner, answer(inner, &view, user, reply, asked));
    }
    Ok(true)
}
