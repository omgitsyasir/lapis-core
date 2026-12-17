//! Asking a mutual friend for the documents of a friend who is away, and answering such a
//! request (`protocol/v1/lapis-identity.md` §12). A relay hands over the signed originals it
//! cached, and of the presence only when the user was last seen. Since 0.1.0-beta.11.

use std::collections::HashMap;

use lapis_domain::{
    FUTURE_SKEW_MS, FriendTokenPayload, Hlc, KIND_FRIEND_TOKEN, KIND_PRESENCE, KIND_PROFILE,
    KIND_RELAY_REQUEST, KIND_STATS, LastSeenHint, RELAY_KINDS, RelayRequestPayload, SignedEnvelope,
    UserId, encode_last_seen,
};
use lapis_store::{DocRow, PutOutcome};
use serde_json::{Value, json};

use super::codes::DocumentError;
use super::peers::Peer;
use super::receive::Received;
use super::sink::{Audience, Outbound};
use crate::EngineEvent;
use crate::engine::Inner;
use crate::user_identity::IdentityError;
use crate::user_identity::api::require_ready;
use crate::user_identity::keys::verify_envelope;

/// How long an answer to a request is accepted.
pub(crate) const REQUEST_TTL_MS: i64 = 600_000;
/// The most requests remembered; the oldest makes room.
pub(crate) const MAX_REQUESTS: usize = 256;
/// A friend token is honoured for one year.
pub(crate) const MAX_TOKEN_AGE_MS: i64 = 365 * 24 * 60 * 60 * 1000;

/// The requests this device is waiting on: `(about, relay)` and when it asked.
#[derive(Debug, Default)]
pub(crate) struct Requests {
    open: HashMap<(UserId, UserId), i64>,
}

impl Requests {
    fn prune(&mut self, now: i64) {
        self.open
            .retain(|_, asked| now.saturating_sub(*asked) <= REQUEST_TTL_MS);
    }

    fn add(&mut self, about: UserId, via: UserId, now: i64) {
        self.prune(now);
        if self.open.len() >= MAX_REQUESTS {
            let oldest = self.open.iter().min_by_key(|(_, asked)| **asked);
            if let Some(key) = oldest.map(|(key, _)| key.clone()) {
                self.open.remove(&key);
            }
        }
        self.open.insert((about, via), now);
    }

    fn waits(&mut self, about: &UserId, via: &UserId, now: i64) -> bool {
        self.prune(now);
        self.open.contains_key(&(about.clone(), via.clone()))
    }

    pub(crate) fn forget(&mut self, user: &UserId) {
        self.open
            .retain(|(about, via), _| about != user && via != user);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.open.len()
    }
}

/// The request to `via` for the documents of `about`, with the friend token `about` gave this
/// user. When to ask is P9-core-03's to decide.
#[allow(dead_code)] // P9-core-03 asks; the tests do now.
pub(crate) fn build_request(
    inner: &Inner,
    about: &UserId,
    via: &UserId,
    token: SignedEnvelope,
) -> Result<Outbound, DocumentError> {
    let view = require_ready(inner)?;
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let now = inner.documents.now_ms();
    let request = RelayRequestPayload {
        version: inner.store.next_version()?.to_string(),
        issued_at_ms: now,
        about: about.clone(),
        token,
        kinds: RELAY_KINDS.iter().map(|k| (*k).to_owned()).collect(),
    };
    request.check()?;
    let envelope = key.sign_envelope(KIND_RELAY_REQUEST, &request.to_payload()?)?;
    let out = Outbound::from_envelope(Audience::User(via.clone()), &envelope, None)?;
    inner
        .documents
        .requests()
        .add(about.clone(), via.clone(), now);
    Ok(out)
}

/// Whether this device asked `via` about `about` within the last 10 minutes.
pub(super) fn requested(inner: &Inner, about: &UserId, via: &UserId) -> bool {
    let now = inner.documents.now_ms();
    inner.documents.requests().waits(about, via, now)
}

/// Whether the token in `request` lets `asker` have the documents of its `about`.
fn token_allows(
    inner: &Inner,
    request: &RelayRequestPayload,
    asker: &UserId,
) -> Result<bool, DocumentError> {
    let about = &request.about;
    let Some(key) = inner.store.peer_key(about)? else {
        return Ok(false);
    };
    let envelope = &request.token;
    if envelope.kind != KIND_FRIEND_TOKEN || envelope.user_id != *about {
        return Ok(false);
    }
    let Ok(bytes) = verify_envelope(envelope, &key) else {
        return Ok(false);
    };
    let Ok(token) = FriendTokenPayload::from_payload(&bytes) else {
        return Ok(false);
    };
    let age = inner.documents.now_ms().saturating_sub(token.issued_at_ms);
    // Too old, or dated further ahead than any document is taken: it would never expire.
    let in_time = (-FUTURE_SKEW_MS..=MAX_TOKEN_AGE_MS).contains(&age);
    if token.issuer != *about || token.holder != *asker || !in_time {
        return Ok(false);
    }
    let revoked = inner.store.document(about, "revokedTokens")?;
    let listed = revoked.is_some_and(|row| {
        let ids = row.doc.get("ids").and_then(Value::as_array);
        ids.is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(&token.token_id)))
    });
    Ok(!listed)
}

fn original(row: Option<DocRow>) -> Option<SignedEnvelope> {
    serde_json::from_str(&row?.envelope?).ok()
}

/// What `about`'s newest profile lets a relay hand over of what was asked for.
fn answers(
    inner: &Inner,
    request: &RelayRequestPayload,
    asker: &UserId,
) -> Result<Vec<Outbound>, DocumentError> {
    let about = &request.about;
    let mut out = Vec::new();
    let Some(profile) = inner.store.document(about, KIND_PROFILE)? else {
        return Ok(out);
    };
    let allowed = |name: &str| {
        let relay = profile.doc.get("relay");
        relay.and_then(|r| r.get(name)).and_then(Value::as_bool) == Some(true)
    };
    let asked = |kind: &str| request.kinds.iter().any(|k| k == kind);
    let to = || Audience::User(asker.clone());
    let relayable = [
        (KIND_PROFILE, allowed("profile")),
        (KIND_STATS, allowed("stats")),
    ];
    for (kind, allowed) in relayable {
        if asked(kind)
            && allowed
            && let Some(envelope) = original(inner.store.document(about, kind)?)
        {
            out.push(Outbound::from_envelope(to(), &envelope, None)?);
        }
    }
    if asked(KIND_PRESENCE) {
        let presence = inner.store.document(about, KIND_PRESENCE)?;
        let seen = presence.and_then(|row| row.doc.get("lastSeenMs").and_then(Value::as_i64));
        if let Some(seen) = seen {
            let bytes = encode_last_seen(&LastSeenHint::new(about.clone(), seen))?;
            out.push(Outbound::from_wire(to(), bytes, None)?);
        }
    }
    Ok(out)
}

/// Answers a verified request of `asker`, who the transport proved is the signer. A refusal
/// sends nothing and says nothing.
pub(super) fn answer(
    inner: &Inner,
    asker: &UserId,
    payload: &[u8],
) -> Result<Received, DocumentError> {
    let request = RelayRequestPayload::from_payload(payload)?;
    request.meta().check(inner.documents.now_ms())?;
    if !token_allows(inner, &request, asker)? {
        return Ok(Received::Answered { sent: 0 });
    }
    let messages = answers(inner, &request, asker)?;
    let sent = messages.len();
    for message in messages {
        inner.documents.send(message);
    }
    Ok(Received::Answered { sent })
}

/// A relay's word of when a friend was last seen: only when asked for, never later than now,
/// only ever raising what is held, and never a state.
pub(super) fn take_last_seen(
    inner: &Inner,
    from: &Peer,
    hint: &LastSeenHint,
) -> Result<Received, DocumentError> {
    let about = &hint.about;
    let via = from.user_id.as_ref();
    let asked = via.is_some_and(|via| requested(inner, about, via));
    if !asked || inner.store.peer_key(about)?.is_none() {
        return Ok(Received::Dropped);
    }
    let now = inner.documents.now_ms();
    let seen = hint.last_seen_ms.min(now);
    let wall = u64::try_from(seen).unwrap_or(0);
    let row = DocRow {
        kind: KIND_PRESENCE.to_owned(),
        version: Hlc::new(wall, 0).to_string(),
        issued_at_ms: seen,
        received_at_ms: now,
        via_relay: true,
        doc: json!({ "lastSeenMs": seen, "hint": true }),
        envelope: None,
    };
    if inner.store.put_document(about, &row)? == PutOutcome::Stale {
        return Ok(Received::Dropped);
    }
    inner.publish(EngineEvent::FriendDocumentsChanged {
        user_id: about.clone(),
        kinds: vec![KIND_PRESENCE.to_owned()],
    });
    Ok(Received::stored(KIND_PRESENCE))
}
