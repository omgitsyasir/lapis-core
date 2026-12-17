//! The invite calls of [`LapisEngine`] (`docs/reference/engine/friends.md`). No lock is held
//! while the transport pairs.

use std::sync::Arc;

use lapis_domain::{
    FriendField, FriendState, InvitePayload, InviteState, TransportId, UserId, check_invite_ttl,
};
use serde_json::json;

use super::codes::FriendError;
use super::dto::{FriendChange, InviteDto, OpenInviteDto};
use super::hello::{self, Greeting};
use super::invite_text::{new_invite, read_invite};
use super::invites::{load_invite, open_invites, write_invite};
use super::records::{load, state_of};
use super::transport::FriendTransport;
use crate::call_rules::CALL_TIME_LIMIT;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::api::require_ready;
use crate::{EngineEvent, LapisEngine, Result};

/// What a sidecar answers when the other side refused the pairing.
const PAIR_REJECTED: &str = "friends.pair-rejected";

fn transport(inner: &Inner) -> std::result::Result<Arc<dyn FriendTransport>, FriendError> {
    inner.friends.transport().ok_or(FriendError::NoTransport)
}

/// A transport call, given no longer than any call may take.
async fn limited<T>(
    call: impl Future<Output = std::result::Result<T, FriendError>>,
) -> std::result::Result<T, FriendError> {
    let late = || FriendError::TransportFailed {
        code: "extension.callTimeout".to_owned(),
        retryable: true,
    };
    let answered = tokio::time::timeout(CALL_TIME_LIMIT, call).await;
    answered.map_err(|_| late())?
}

fn open(
    inner: &Inner,
    ttl_seconds: u32,
    pairing: String,
) -> std::result::Result<InviteDto, FriendError> {
    let view = require_ready(inner)?;
    let now = inner.documents.now_ms();
    let (record, made) = new_invite(&view.user_id, ttl_seconds, now, pairing)?;
    write_invite(inner, &view, record, InviteState::Open)?;
    Ok(made)
}

fn list(inner: &Inner) -> std::result::Result<Vec<OpenInviteDto>, FriendError> {
    let view = require_ready(inner)?;
    let open = open_invites(&inner.store, &view, inner.documents.now_ms())?;
    Ok(open
        .into_iter()
        .map(|invite| OpenInviteDto {
            invite_id: invite.invite_id,
            created_at_ms: invite.created_at_ms,
            expires_at_ms: invite.expires_at_ms,
        })
        .collect())
}

fn cancel(inner: &Inner, invite_id: &str) -> std::result::Result<(), FriendError> {
    let view = require_ready(inner)?;
    let Some(invite) = load_invite(&inner.store, &view, invite_id)? else {
        return Err(FriendError::InviteInvalid {
            paths: vec!["/inviteId".to_owned()],
        });
    };
    match invite.state {
        InviteState::Open => write_invite(inner, &view, invite, InviteState::Cancelled),
        InviteState::Cancelled => Ok(()),
        InviteState::Used => Err(FriendError::InviteUsed),
    }
}

/// The invite in `input`, when this user may accept it.
fn acceptable(inner: &Inner, input: &str) -> std::result::Result<InvitePayload, FriendError> {
    let view = require_ready(inner)?;
    let invite = read_invite(input, &view.user_id, inner.documents.now_ms())?;
    if state_of(&inner.store, &invite.user_id)? == Some(FriendState::Blocked) {
        return Err(FriendError::Blocked);
    }
    Ok(invite)
}

/// Records our request over `paired` and says `hello` with the secret, alone: the rest follows
/// their answer. A friend stays one.
fn request(
    inner: &Inner,
    invite: InvitePayload,
    paired: TransportId,
) -> std::result::Result<UserId, FriendError> {
    let view = require_ready(inner)?;
    let user = invite.user_id;
    // Again when a merge moved the record between the read and the write.
    let (held, state) = loop {
        let held = load(&inner.store, &user)?.map(|record| record.state);
        let state = match held {
            Some(FriendState::Blocked) => return Err(FriendError::Blocked),
            Some(FriendState::Friend) => FriendState::Friend,
            _ => FriendState::Outgoing,
        };
        let now = json!(inner.documents.now_ms());
        let mut fields = vec![
            (FriendField::PairTransport, Some(json!(paired))),
            (FriendField::State, Some(json!(state))),
            (FriendField::AddedAtMs, Some(now)),
        ];
        if held.is_none() {
            // Their answer is taken even when their clock is behind the removal.
            fields.push((FriendField::HelloAtMs, None));
        }
        let store = &inner.store;
        if store.write_friend_fields_if(&user, held, &fields, None)? {
            break (held, state);
        }
    };
    if held.is_none() {
        inner.friends.hellos.forget(&user);
    }
    if held != Some(state) {
        inner.publish(EngineEvent::FriendChanged {
            user_id: user.clone(),
            state: FriendChange::from(state),
        });
    }
    let greeting = Greeting {
        invite_secret: Some(invite.secret),
        wants_reply: true,
        reach: std::slice::from_ref(&paired),
        ..Greeting::default()
    };
    hello::send(inner, &view, &user, greeting)?;
    Ok(user)
}

impl LapisEngine {
    /// Makes an invite that one user can accept once within `ttl_seconds` (60 to 604800).
    /// Since 0.1.0-beta.12.
    pub async fn create_invite(&self, ttl_seconds: u32) -> Result<InviteDto> {
        self.run(|inner| async move {
            check_invite_ttl(u64::from(ttl_seconds)).map_err(|_| FriendError::InviteInvalid {
                paths: vec!["/ttlSeconds".to_owned()],
            })?;
            blocking(&inner, |inner| {
                require_ready(inner).map_err(FriendError::from)?;
                Ok(())
            })
            .await?;
            transport(&inner)?;
            // So that whoever redeems the invite does not meet a stale forget.
            let _no_forget = inner.friends.forgets.write().await;
            let pairing = limited(transport(&inner)?.pair_start(ttl_seconds)).await?;
            let _one = inner.friends.lock.lock().await;
            blocking(&inner, move |inner| Ok(open(inner, ttl_seconds, pairing)?)).await
        })
        .await
    }

    /// The invites that can still be accepted, oldest first. Since 0.1.0-beta.12.
    pub async fn invites(&self) -> Result<Vec<OpenInviteDto>> {
        self.blocking(|inner| Ok(list(inner)?)).await
    }

    /// Withdraws an invite: a `hello` with its secret then asks like any stranger's. Since
    /// 0.1.0-beta.12.
    pub async fn cancel_invite(&self, invite_id: &str) -> Result<()> {
        let invite_id = invite_id.to_owned();
        self.run(|inner| async move {
            let _one = inner.friends.lock.lock().await;
            blocking(&inner, move |inner| Ok(cancel(inner, &invite_id)?)).await
        })
        .await
    }

    /// Accepts an invite, as its text or payload: pairs with the inviter, records the request
    /// and returns their UserID. Since 0.1.0-beta.12.
    pub async fn accept_invite(&self, invite: &str) -> Result<UserId> {
        let input = invite.to_owned();
        self.run(|inner| async move {
            let invite = blocking(&inner, move |inner| Ok(acceptable(inner, &input)?)).await?;
            // No forget is in flight while this pairs.
            let _no_forget = inner.friends.forgets.write().await;
            let call = transport(&inner)?.pair_accept(invite.pairing.clone());
            let paired = limited(call).await.map_err(|error| match error {
                FriendError::TransportFailed { ref code, .. } if code == PAIR_REJECTED => {
                    FriendError::InviteInvalid {
                        paths: vec!["/pairing".to_owned()],
                    }
                }
                other => other,
            })?;
            let _one = inner.friends.lock.lock().await;
            blocking(&inner, move |inner| Ok(request(inner, invite, paired)?)).await
        })
        .await
    }
}
