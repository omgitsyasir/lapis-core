//! `friend_settings` and `set_friend_settings` (`docs/reference/engine/friends.md`): what this
//! device does about friends. Since 0.1.0-beta.12.

use lapis_domain::{FRIENDS_TOASTS_KEY, SettingKey};
use lapis_store::{Store, StoreError};
use serde::{Deserialize, Serialize};

use crate::{LapisEngine, Result};

fn toasts_key() -> SettingKey<bool> {
    SettingKey::fixed(&FRIENDS_TOASTS_KEY)
}

/// Whether friend notices go to running games: yes until it is set.
pub(crate) fn toasts_in_game(store: &Store) -> std::result::Result<bool, StoreError> {
    Ok(store.setting(&toasts_key())?.unwrap_or(true))
}

/// The friend settings in force. They belong to this device and are never synced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendSettings {
    /// Whether running games are told of friends.
    pub toasts_in_game: bool,
}

/// A change of the friend settings; a member left out keeps its value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendSettingsInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toasts_in_game: Option<bool>,
}

fn read(store: &Store) -> std::result::Result<FriendSettings, StoreError> {
    Ok(FriendSettings {
        toasts_in_game: toasts_in_game(store)?,
    })
}

impl LapisEngine {
    /// The friend settings of this device. Needs no identity. Since 0.1.0-beta.12.
    pub async fn friend_settings(&self) -> Result<FriendSettings> {
        self.blocking(|inner| Ok(read(&inner.store)?)).await
    }

    /// Changes the friend settings and returns them as they now are. Since 0.1.0-beta.12.
    pub async fn set_friend_settings(&self, input: FriendSettingsInput) -> Result<FriendSettings> {
        self.blocking(move |inner| {
            if let Some(toasts) = input.toasts_in_game {
                inner.store.set_setting(&toasts_key(), &toasts)?;
            }
            Ok(read(&inner.store)?)
        })
        .await
    }
}
