//! What a transport carries (`protocol/v1/lapis-identity.md` §14): a signed envelope as JSON,
//! or one of two unsigned plain wrappers. A `forward` carries the complete wire bytes of
//! another message, base64url inside plain JSON: wrapping a maximum 34 KiB envelope gives
//! about 46.6 KB, within the 46 KiB cap, where a signed wrapper would not fit. It needs no
//! signature because the message inside is signed and the carrier is the authenticated
//! own-device group.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    DocumentFormatError, LastSeenHint, MAX_ENVELOPE_BYTES, MAX_WIRE_BYTES, SignedEnvelope, UserId,
    base64url_decode, base64url_encode, document_token::KIND_LAST_SEEN,
};

/// The `kind` of the unsigned forward wrapper.
pub const KIND_FORWARD: &str = "forward";

/// A message as parsed from the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wire {
    Envelope(SignedEnvelope),
    Forward { to: UserId, message: Vec<u8> },
    LastSeen(LastSeenHint),
}

#[derive(Serialize, Deserialize)]
struct ForwardWire {
    kind: String,
    to: String,
    message: String,
}

fn too_large(bytes: usize) -> DocumentFormatError {
    DocumentFormatError::TooLarge { bytes }
}

/// Reads one message: over [`MAX_WIRE_BYTES`] is `TooLarge`; a body that is neither an
/// envelope nor a known wrapper is `Invalid`.
pub fn parse_wire(bytes: &[u8]) -> Result<Wire, DocumentFormatError> {
    if bytes.len() > MAX_WIRE_BYTES {
        return Err(too_large(bytes.len()));
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
    match value.get("kind").and_then(Value::as_str) {
        Some(KIND_FORWARD) => forward(value),
        Some(KIND_LAST_SEEN) => {
            let hint: LastSeenHint =
                serde_json::from_value(value).map_err(|_| DocumentFormatError::whole())?;
            hint.check()?;
            Ok(Wire::LastSeen(hint))
        }
        Some(_) => {
            let envelope: SignedEnvelope =
                serde_json::from_value(value).map_err(|_| DocumentFormatError::whole())?;
            envelope.check()?;
            Ok(Wire::Envelope(envelope))
        }
        None => Err(DocumentFormatError::whole()),
    }
}

fn forward(value: Value) -> Result<Wire, DocumentFormatError> {
    let wrapper: ForwardWire =
        serde_json::from_value(value).map_err(|_| DocumentFormatError::whole())?;
    let to = UserId::parse(&wrapper.to).map_err(|_| DocumentFormatError::at("/to"))?;
    let message =
        base64url_decode(&wrapper.message).map_err(|_| DocumentFormatError::at("/message"))?;
    if message.is_empty() {
        return Err(DocumentFormatError::at("/message"));
    }
    if message.len() > MAX_ENVELOPE_BYTES {
        return Err(too_large(message.len()));
    }
    Ok(Wire::Forward { to, message })
}

/// The wire bytes of an envelope: its JSON, refused over 34 KiB.
pub fn encode_envelope(envelope: &SignedEnvelope) -> Result<Vec<u8>, DocumentFormatError> {
    envelope.check()?;
    let bytes = serde_json::to_vec(envelope).map_err(|_| DocumentFormatError::whole())?;
    if bytes.len() > MAX_WIRE_BYTES {
        return Err(too_large(bytes.len()));
    }
    Ok(bytes)
}

/// The wire bytes of a `forward` of `wire_bytes` to `to`: refused when the inner message is over
/// 34 KiB or the result over 46 KiB.
pub fn encode_forward(to: &UserId, wire_bytes: &[u8]) -> Result<Vec<u8>, DocumentFormatError> {
    if wire_bytes.len() > MAX_ENVELOPE_BYTES {
        return Err(too_large(wire_bytes.len()));
    }
    let wrapper = ForwardWire {
        kind: KIND_FORWARD.to_owned(),
        to: to.to_string(),
        message: base64url_encode(wire_bytes),
    };
    let bytes = serde_json::to_vec(&wrapper).map_err(|_| DocumentFormatError::whole())?;
    if bytes.len() > MAX_WIRE_BYTES {
        return Err(too_large(bytes.len()));
    }
    Ok(bytes)
}

/// The wire bytes of a last-seen hint.
pub fn encode_last_seen(hint: &LastSeenHint) -> Result<Vec<u8>, DocumentFormatError> {
    hint.check()?;
    serde_json::to_vec(hint).map_err(|_| DocumentFormatError::whole())
}

#[cfg(test)]
#[path = "document_wire_tests.rs"]
mod tests;
