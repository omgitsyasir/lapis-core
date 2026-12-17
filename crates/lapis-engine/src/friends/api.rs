//! The friend calls of [`LapisEngine`] (`docs/reference/engine/friends.md`).

use lapis_domain::{FriendField, FriendState, Hlc, ProfilePayload, TransportId};
use serde_json::json;

use super::codes::FriendError;
use super::dto::{FriendChange, FriendDto, describe};
use super::hello::{self, Greeting};
use super::records::load_all;
use super::removal::{self, existing};
use super::tokens::token_for;
use super::transport::depart;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::api::require_ready;
use crate::{EngineEvent, LapisEngine, Result};

/// A nickname as it is kept: trimmed, none when empty, held to the rules of a display name.
fn checked_nickname(nickname: Option<&str>) -> Result<Option<String>, FriendError> {
    let Some(name) = nickname.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    ProfilePayload::new(Hlc::new(0, 0), 0, name)
        .check()
        .map_err(|_| FriendError::Nickname)?;
    Ok(Some(name.to_owned()))
}

fn name(inner: &Inner, user_id: &str, nickname: Option<&str>) -> Result<(), FriendError> {
    require_ready(inner)?;
    let record = existing(inner, user_id)?;
    let nickname = checked_nickname(nickname)?;
    if record.nickname == nickname {
        return Ok(());
    }
    let change = [(FriendField::Nickname, nickname.map(|n| json!(n)))];
    inner.store.write_friend_fields(&record.user_id, &change)?;
    inner.publish(EngineEvent::FriendChanged {
        user_id: record.user_id,
        state: record.state.into(),
    });
    Ok(())
}

fn accept(inner: &Inner, user_id: &str) -> Result<(), FriendError> {
    let view = require_ready(inner)?;
    let record = existing(inner, user_id)?;
    match record.state {
        FriendState::Friend => return Ok(()),
        FriendState::Blocked => return Err(FriendError::Blocked),
        // Our own request: they decide it.
        FriendState::Outgoing => return Err(FriendError::Unknown),
        FriendState::Incoming => {}
    }
    token_for(inner, &view, &record)?;
    let change = [
        (FriendField::State, Some(json!(FriendState::Friend))),
        (
            FriendField::AddedAtMs,
            Some(json!(inner.documents.now_ms())),
        ),
    ];
    let asked = Some(FriendState::Incoming);
    let store = &inner.store;
    if !store.write_friend_fields_if(&record.user_id, asked, &change, None)? {
        return Err(FriendError::Unknown);
    }
    inner.publish(EngineEvent::FriendChanged {
        user_id: record.user_id.clone(),
        state: FriendChange::Friend,
    });
    // Their request stays `outgoing` until they hear this.
    let greeting = Greeting {
        publication: true,
        ..Greeting::default()
    };
    let sent = hello::send(inner, &view, &record.user_id, greeting);
    hello::report(inner, sent);
    Ok(())
}

impl LapisEngine {
    /// A removal or a block: the local steps, then what the transport is to forget.
    async fn part(
        &self,
        user_id: &str,
        work: fn(&Inner, &str) -> std::result::Result<Vec<TransportId>, FriendError>,
    ) -> Result<()> {
        let user = user_id.to_owned();
        self.run(|inner| async move {
            let forget = {
                let _one = inner.friends.lock.lock().await;
                blocking(&inner, move |inner| Ok(work(inner, &user)?)).await?
            };
            depart(&inner, forget);
            Ok(())
        })
        .await
    }

    /// Runs `work` under `friends.lock`.
    async fn with_friends(
        &self,
        work: impl FnOnce(&Inner) -> std::result::Result<(), FriendError> + Send + 'static,
    ) -> Result<()> {
        self.run(|inner| async move {
            let _one = inner.friends.lock.lock().await;
            blocking(&inner, move |inner| Ok(work(inner)?)).await
        })
        .await
    }

    /// Every friend, request and blocked user, by UserID. Needs a ready identity. Since
    /// 0.1.0-beta.12.
    pub async fn friends(&self) -> Result<Vec<FriendDto>> {
        self.blocking(|inner| {
            require_ready(inner).map_err(FriendError::from)?;
            let records = load_all(&inner.store).map_err(FriendError::from)?;
            let friends = records.into_iter().map(|r| describe(inner, r));
            Ok(friends.collect::<std::result::Result<_, _>>()?)
        })
        .await
    }

    /// Sets or clears the name this user gives another. `friends.unknown` without a record,
    /// `document.invalid` for a name a display name could not be. Since 0.1.0-beta.12.
    pub async fn set_nickname(&self, user_id: &str, nickname: Option<&str>) -> Result<()> {
        let (user, nickname) = (user_id.to_owned(), nickname.map(str::to_owned));
        self.with_friends(move |inner| name(inner, &user, nickname.as_deref()))
            .await
    }

    /// Accepts an incoming request. Since 0.1.0-beta.12.
    pub async fn accept_friend(&self, user_id: &str) -> Result<()> {
        let user = user_id.to_owned();
        self.with_friends(move |inner| accept(inner, &user)).await
    }

    /// Removes a friend or a request, locally and at once: revokes their token and asks the
    /// transport once to forget their peers. They are not told. Since 0.1.0-beta.12.
    pub async fn remove_friend(&self, user_id: &str) -> Result<()> {
        self.part(user_id, removal::remove).await
    }

    /// Blocks a user without telling them, and asks the transport once to forget their
    /// peers. Since 0.1.0-beta.12.
    pub async fn block(&self, user_id: &str) -> Result<()> {
        self.part(user_id, removal::block).await
    }

    /// Deletes the record of a blocked user. Since 0.1.0-beta.12.
    pub async fn unblock(&self, user_id: &str) -> Result<()> {
        let user = user_id.to_owned();
        self.with_friends(move |inner| removal::unblock(inner, &user))
            .await
    }
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
