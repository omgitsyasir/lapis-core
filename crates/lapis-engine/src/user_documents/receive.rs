//! What a transport hands the engine (`protocol/v1/lapis-identity.md` §13.1, §14). The order is
//! the rule: the rate limit, the size and the wire form, then the signature against the key of
//! a known user, then the checks of the kind, then the cache. Nothing of an unknown sender is
//! kept. Since 0.1.0-beta.11.

use std::sync::Arc;

use lapis_domain::{
    DiagnosticLevel, DiagnosticSource, DocMeta, DocumentKind, KIND_AVATAR_CHUNK, KIND_KEY_ROTATION,
    KIND_OWN_PRESENCE, KIND_PROFILE, KIND_RELAY_REQUEST, KIND_STATS, MAX_ENVELOPE_BYTES,
    MAX_WIRE_BYTES, OpKind, SignedEnvelope, UserId, Wire, decode_chunk_payload, parse_wire,
};
use lapis_store::{DocRow, PutOutcome, StoreError};

use super::codes::{DocumentError, RATE_LIMITED};
use super::peers::Peer;
use super::rate_limit::Sender;
use super::receive_checks::{Checked, check};
use super::{avatar_assembly, relay, rotation_seen};
use crate::EngineEvent;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::IdentityError;
use crate::user_identity::api::require_ready;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::view::IdentityView;

/// What became of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Received {
    /// Taken in; `kinds` name what changed in the cache (none for an avatar chunk that
    /// completed nothing, and for `ownPresence`).
    Stored { kinds: Vec<String> },
    /// An own device asks this one to deliver `message` to `to`'s devices (P9-core-03).
    Forwarded { to: UserId, message: Vec<u8> },
    /// Not the documents' business: a kind P9-core-03 owns, or an unknown signer.
    Unhandled { kind: String },
    /// A relay request was answered with `sent` messages; none when it was refused.
    Answered { sent: usize },
    /// Ignored without a word: over the rate limit, or not asked for.
    Dropped,
}

impl Received {
    pub(super) fn stored(kind: &str) -> Self {
        Self::Stored {
            kinds: vec![kind.to_owned()],
        }
    }

    pub(super) fn nothing_new() -> Self {
        Self::Stored { kinds: Vec::new() }
    }

    fn unhandled(kind: &str) -> Self {
        Self::Unhandled {
            kind: kind.to_owned(),
        }
    }
}

/// Takes in one message from `from`. Needs a ready identity.
#[allow(dead_code)] // P9-core-03 calls it with what the transport carries; the tests do now.
pub(crate) async fn receive(
    inner: &Arc<Inner>,
    from: Peer,
    bytes: &[u8],
) -> Result<Received, DocumentError> {
    let engine = |error| DocumentError::Identity(IdentityError::Engine(error));
    let _open = inner.enter().map_err(engine)?;
    // A message over the cap is not even copied.
    let bytes = (bytes.len() <= MAX_WIRE_BYTES).then(|| bytes.to_vec());
    let outcome = blocking(inner, move |inner| {
        Ok(pipeline(inner, &from, bytes.as_deref()))
    })
    .await;
    outcome.map_err(engine)?
}

/// The bucket of a sender: its own for a known friend or for this user, else the shared one.
fn bucket(inner: &Inner, from: &Peer) -> Result<Sender, DocumentError> {
    let Some(user) = &from.user_id else {
        return Ok(None);
    };
    let known = inner.store.peer_key(user)?.is_some()
        || !inner
            .store
            .identity_op_versions(OpKind::UserKey, user.as_str())?
            .is_empty();
    Ok(known.then(|| user.clone()))
}

fn dropped(inner: &Inner, sender: &Sender, now: i64) -> Received {
    if inner.documents.limits().report(sender, now) {
        let who = sender.as_ref().map_or("unknown senders", UserId::as_str);
        let message = format!("messages over the rate limit were dropped: {who}");
        let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
        let entry = crate::diagnostics::entry(level, source, RATE_LIMITED, message, None);
        inner.log.write(vec![entry]);
    }
    Received::Dropped
}

fn pipeline(inner: &Inner, from: &Peer, bytes: Option<&[u8]>) -> Result<Received, DocumentError> {
    let sender = bucket(inner, from)?;
    let now = inner.documents.now_ms();
    let admitted = inner.documents.limits().message(&sender, now);
    if !admitted {
        return Ok(dropped(inner, &sender, now));
    }
    let view = require_ready(inner)?;
    let bytes = bytes.ok_or(DocumentError::TooLarge)?;
    match parse_wire(bytes)? {
        // Only the own-device group may ask this device to deliver something.
        Wire::Forward { to, message } if from.user_id.as_ref() == Some(&view.user_id) => {
            Ok(Received::Forwarded { to, message })
        }
        Wire::Forward { .. } => Ok(Received::unhandled("forward")),
        Wire::LastSeen(hint) => relay::take_last_seen(inner, from, &hint),
        Wire::Envelope(envelope) => {
            let kind = envelope.kind.as_str();
            let document = DocumentKind::is_document(kind);
            let others = [KIND_AVATAR_CHUNK, KIND_OWN_PRESENCE, KIND_RELAY_REQUEST];
            if !document && !others.contains(&kind) {
                return Ok(Received::unhandled(kind));
            }
            if bytes.len() > MAX_ENVELOPE_BYTES {
                return Err(DocumentError::TooLarge);
            }
            let over = document && !inner.documents.limits().document(&sender, now);
            if over {
                return Ok(dropped(inner, &sender, now));
            }
            if kind == KIND_OWN_PRESENCE {
                return own_presence(inner, &view, from, &envelope);
            }
            signed(inner, from, &envelope, now)
        }
    }
}

fn own_presence(
    inner: &Inner,
    view: &IdentityView,
    from: &Peer,
    envelope: &SignedEnvelope,
) -> Result<Received, DocumentError> {
    let own_user = from.user_id.as_ref() == Some(&view.user_id);
    let Some(device) = from.device_id.as_deref().filter(|_| own_user) else {
        return Ok(Received::Dropped);
    };
    super::own_presence::accept_own_presence(inner, view, device, envelope)?;
    Ok(Received::nothing_new())
}

/// An envelope that must be signed by a known friend.
fn signed(
    inner: &Inner,
    from: &Peer,
    envelope: &SignedEnvelope,
    now: i64,
) -> Result<Received, DocumentError> {
    let kind = envelope.kind.as_str();
    let user = &envelope.user_id;
    let Some(key) = inner.store.peer_key(user)? else {
        // An accepted rotation is repeated under the key that is not known any more; the
        // kind is the documents' own, so it is not handed on.
        return Ok(match kind {
            KIND_KEY_ROTATION => Received::Dropped,
            _ => Received::unhandled(kind),
        });
    };
    let payload = verify_envelope(envelope, &key).map_err(|_| DocumentError::BadSignature)?;
    if kind == KIND_KEY_ROTATION {
        // Both signatures prove it, whoever carries it.
        return rotation_seen::take(inner, envelope, &payload);
    }
    let relayed = from.user_id.as_ref() != Some(user);
    match kind {
        KIND_AVATAR_CHUNK | KIND_RELAY_REQUEST if relayed => Ok(Received::Dropped),
        KIND_AVATAR_CHUNK => chunk(inner, user, &payload, now),
        KIND_RELAY_REQUEST => relay::answer(inner, user, &payload),
        _ => {
            let asked = || {
                let via = from.user_id.as_ref();
                [KIND_PROFILE, KIND_STATS].contains(&kind)
                    && via.is_some_and(|via| relay::requested(inner, user, via))
            };
            if relayed && !asked() {
                return Ok(Received::Dropped);
            }
            match check(kind, &payload, now)? {
                Some(document) => store(inner, envelope, document, relayed, now),
                None => Ok(Received::unhandled(kind)),
            }
        }
    }
}

fn chunk(
    inner: &Inner,
    user: &UserId,
    payload: &[u8],
    now: i64,
) -> Result<Received, DocumentError> {
    let (header, raw) = decode_chunk_payload(payload)?;
    let meta = DocMeta {
        version: header.version.clone(),
        issued_at_ms: header.issued_at_ms,
    };
    meta.check(now)?;
    Ok(if avatar_assembly::take_chunk(inner, user, &header, raw)? {
        Received::stored("avatar")
    } else {
        Received::nothing_new()
    })
}

fn store(
    inner: &Inner,
    envelope: &SignedEnvelope,
    document: Checked,
    via_relay: bool,
    now: i64,
) -> Result<Received, DocumentError> {
    let user = &envelope.user_id;
    let text = serde_json::to_string(envelope).map_err(StoreError::from)?;
    let row = DocRow {
        kind: document.kind.to_owned(),
        version: document.version,
        issued_at_ms: document.issued_at_ms,
        received_at_ms: now,
        via_relay,
        doc: document.doc,
        envelope: Some(text),
    };
    if inner.store.put_document(user, &row)? == PutOutcome::Stale {
        return Err(DocumentError::Stale);
    }
    inner.publish(EngineEvent::FriendDocumentsChanged {
        user_id: user.clone(),
        kinds: vec![document.kind.to_owned()],
    });
    if document.kind == KIND_PROFILE {
        // The profile is stored whatever becomes of its avatar, which is sent again later.
        let _ = avatar_assembly::profile_stored(inner, user);
    }
    Ok(Received::stored(document.kind))
}
