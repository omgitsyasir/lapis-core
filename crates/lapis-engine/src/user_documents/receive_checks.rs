//! The checks of each cached document before it is stored (`protocol/v1/lapis-identity.md`
//! §9 to §12): the size, the typed payload with its limits, and the 10-minute rule. What is
//! kept is the payload written again from its type, so unknown members never reach the host.
//! Since 0.1.0-beta.11.

use lapis_domain::{
    DocMeta, KIND_PRESENCE, KIND_PROFILE, KIND_REVOKED_TOKENS, KIND_STATS, PresencePayload,
    ProfilePayload, RevokedTokensPayload, StatsPayload, check_payload_size,
};
use lapis_store::StoreError;
use serde::Serialize;
use serde_json::Value;

use super::codes::DocumentError;

/// A document that passed.
#[derive(Debug)]
pub(super) struct Checked {
    pub kind: &'static str,
    pub version: String,
    pub issued_at_ms: i64,
    pub doc: Value,
}

fn checked<T: Serialize>(
    kind: &'static str,
    meta: DocMeta,
    payload: &T,
    now_ms: i64,
) -> Result<Checked, DocumentError> {
    meta.check(now_ms)?;
    Ok(Checked {
        kind,
        version: meta.version,
        issued_at_ms: meta.issued_at_ms,
        doc: serde_json::to_value(payload).map_err(StoreError::from)?,
    })
}

/// Reads the signed `bytes` as a document of `kind`; `None` for a kind that is not cached.
pub(super) fn check(
    kind: &str,
    bytes: &[u8],
    now_ms: i64,
) -> Result<Option<Checked>, DocumentError> {
    check_payload_size(bytes.len())?;
    let found = match kind {
        KIND_PROFILE => {
            let mut payload = ProfilePayload::from_payload(bytes)?;
            payload.normalize();
            checked(KIND_PROFILE, payload.meta(), &payload, now_ms)?
        }
        KIND_PRESENCE => {
            let payload = PresencePayload::from_payload(bytes)?;
            checked(KIND_PRESENCE, payload.meta(), &payload, now_ms)?
        }
        KIND_STATS => {
            let payload = StatsPayload::from_payload(bytes)?;
            checked(KIND_STATS, payload.meta(), &payload, now_ms)?
        }
        KIND_REVOKED_TOKENS => {
            let payload = RevokedTokensPayload::from_payload(bytes)?;
            checked(KIND_REVOKED_TOKENS, payload.meta(), &payload, now_ms)?
        }
        _ => return Ok(None),
    };
    Ok(Some(found))
}
