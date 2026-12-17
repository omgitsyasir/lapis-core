//! The `hello` this user sends and what follows it (`protocol/v1/lapis-identity.md` §16.3):
//! the publication to a user who may not have it. Nothing follows the `hello` of an accepted
//! invite, whose transport is not proven yet.

use lapis_domain::{
    DiagnosticLevel, DiagnosticSource, HelloPayload, KIND_HELLO, TransportId, UserId,
    base64url_encode,
};

use super::codes::FriendError;
use super::records::load;
use super::tokens::{QUEUE_TTL_SECONDS, token_for};
use crate::engine::Inner;
use crate::user_documents::outbound::current_publication;
use crate::user_documents::sink::{Audience, Outbound};
use crate::user_identity::IdentityError;
use crate::user_identity::view::IdentityView;

/// What one `hello` says and takes with it. No `Debug`: the secret is in it.
#[derive(Default)]
pub(super) struct Greeting<'a> {
    pub invite_secret: Option<String>,
    pub wants_reply: bool,
    /// Whether the publication follows.
    pub publication: bool,
    /// Transports to use when the record names none.
    pub reach: &'a [TransportId],
}

fn to_user(inner: &Inner, user: &UserId, reach: &[TransportId], mut out: Outbound) {
    out.audience = Audience::User(user.clone());
    out.reach = reach.to_vec();
    inner.documents.send(out);
}

/// Sends the publication to a user who may not have it.
pub(super) fn follow(inner: &Inner, user: &UserId, reach: &[TransportId]) {
    for out in current_publication(inner) {
        to_user(inner, user, reach, out);
    }
}

/// Sends the signed `hello` to `user`, who has a record, then what follows it. The record is
/// written before: the token it names is issued when there is none.
pub(super) fn send(
    inner: &Inner,
    view: &IdentityView,
    user: &UserId,
    greeting: Greeting<'_>,
) -> Result<(), FriendError> {
    let record = load(&inner.store, user)?.ok_or(FriendError::Unknown)?;
    let token = token_for(inner, view, &record)?;
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let own = view
        .live_certificate(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let hello = HelloPayload {
        issued_at_ms: inner.friends.hellos.stamp(inner.documents.now_ms()),
        to: user.clone(),
        public_key: base64url_encode(&view.public_key),
        certificate: own.envelope.clone(),
        token,
        invite_secret: greeting.invite_secret,
        wants_reply: greeting.wants_reply,
    };
    hello.check()?;
    let envelope = key.sign_envelope(KIND_HELLO, &hello.to_payload()?)?;
    let ttl = Some(QUEUE_TTL_SECONDS);
    let out = Outbound::from_envelope(Audience::User(user.clone()), &envelope, ttl)?;
    to_user(inner, user, greeting.reach, out);
    if greeting.publication {
        follow(inner, user, greeting.reach);
    }
    Ok(())
}

/// Logs what could not be sent: the change of the record it goes with stands.
pub(super) fn report(inner: &Inner, sent: Result<(), FriendError>) {
    if let Err(error) = sent {
        let message = format!("a hello could not be sent: {error}");
        let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
        let code = crate::EngineError::from(error).code;
        let entry = crate::diagnostics::entry(level, source, code, message, None);
        inner.log.write(vec![entry]);
    }
}
