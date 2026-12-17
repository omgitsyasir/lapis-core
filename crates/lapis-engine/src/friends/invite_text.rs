//! Making an invite to hand over and reading one that was handed over
//! (`protocol/v1/lapis-identity.md` §16.2). The secret leaves in the payload only.

use lapis_domain::{
    DocumentFormatError, INVITE_SECRET_BYTES, InvitePayload, InviteRecordPayload, InviteState,
    UserId, base64url_encode, invite_secret_hash,
};

use super::codes::FriendError;
use super::dto::InviteDto;
use crate::user_identity::random::random_bytes;

fn invalid(error: DocumentFormatError) -> FriendError {
    let paths = match error {
        DocumentFormatError::Invalid { paths } => paths,
        _ => Vec::new(),
    };
    FriendError::InviteInvalid { paths }
}

/// A new invite of `user`: the record to sign, not yet versioned, and what the host gets.
pub(super) fn new_invite(
    user: &UserId,
    ttl_seconds: u32,
    now_ms: i64,
    pairing: String,
) -> Result<(InviteRecordPayload, InviteDto), FriendError> {
    let secret = base64url_encode(&random_bytes::<INVITE_SECRET_BYTES>()?);
    let invite_id: String = random_bytes::<16>()?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let expires_at_ms = now_ms.saturating_add(i64::from(ttl_seconds) * 1000);
    let record = InviteRecordPayload {
        version: String::new(),
        invite_id: invite_id.clone(),
        secret_hash: invite_secret_hash(&secret).map_err(invalid)?,
        created_at_ms: now_ms,
        expires_at_ms,
        state: InviteState::Open,
    };
    let payload = InvitePayload {
        v: 1,
        user_id: user.clone(),
        secret,
        expires_at_ms,
        pairing,
    };
    let made = InviteDto {
        invite_id,
        payload: payload.to_json().map_err(invalid)?,
        text: payload.to_text().map_err(invalid)?,
        expires_at_ms,
    };
    Ok((record, made))
}

/// The payload of `input`, the text form or the JSON, that `own` may accept at `now_ms`.
pub(super) fn read_invite(
    input: &str,
    own: &UserId,
    now_ms: i64,
) -> Result<InvitePayload, FriendError> {
    let payload = InvitePayload::parse(input).map_err(invalid)?;
    if payload.user_id == *own {
        return Err(FriendError::InviteInvalid {
            paths: vec!["/userId".to_owned()],
        });
    }
    if now_ms >= payload.expires_at_ms {
        return Err(FriendError::InviteExpired);
    }
    Ok(payload)
}
