//! The way in for what a friend transport carries: a `hello` goes to its handler, every
//! other message to the documents (`protocol/v1/lapis-identity.md` §16.3). The
//! documents' pipeline is asked first for all of them, so the rate limit, the size and the
//! gate of blocked and pending users hold here too.

use std::sync::Arc;

use lapis_domain::{KIND_HELLO, MAX_ENVELOPE_BYTES, TransportId, Wire, parse_wire};

use super::{contact, hello_in};
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_documents::codes::DocumentError;
use crate::user_documents::peers::Peer;
use crate::user_documents::receive::{Received, receive};
use crate::user_identity::IdentityError;

/// Takes in one message from `from`, which came over `via` when the transport says so. Needs a
/// ready identity.
pub(crate) async fn take(
    inner: &Arc<Inner>,
    from: Peer,
    via: Option<TransportId>,
    bytes: &[u8],
) -> Result<Received, DocumentError> {
    let outcome = handled(inner, from.clone(), via.clone(), bytes).await;
    if let Some(via) = via {
        contact::received(inner, from, via, bytes, &outcome).await;
    }
    outcome
}

async fn handled(
    inner: &Arc<Inner>,
    from: Peer,
    via: Option<TransportId>,
    bytes: &[u8],
) -> Result<Received, DocumentError> {
    let outcome = receive(inner, from.clone(), bytes).await?;
    let Received::Unhandled { kind } = &outcome else {
        return Ok(outcome);
    };
    if kind != KIND_HELLO {
        return Ok(outcome);
    }
    let Wire::Envelope(envelope) = parse_wire(bytes)? else {
        return Ok(outcome);
    };
    if bytes.len() > MAX_ENVELOPE_BYTES {
        return Err(DocumentError::TooLarge);
    }
    let kind = envelope.kind.clone();
    let engine = |error| DocumentError::Identity(IdentityError::Engine(error));
    let _open = inner.enter().map_err(engine)?;
    let taken = {
        let _one = inner.friends.lock.lock().await;
        blocking(inner, move |inner| {
            Ok(hello_in::take(inner, &envelope, via.as_ref())?)
        })
        .await
        .map_err(engine)?
    };
    Ok(if taken {
        Received::stored(&kind)
    } else {
        Received::Dropped
    })
}
