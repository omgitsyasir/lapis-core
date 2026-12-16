//! Launch actions that came from another device, and merged games
//! (`protocol/v1/lapis-sync.md` §5.1, §8). An action written elsewhere is code: it waits here
//! for the player's word and is never run until accepted.

use std::collections::HashMap;

use lapis_domain::GameEntity;
use uuid::Uuid;

use crate::library_error::game_not_found;
use crate::sync_save_dto::PendingActionDto;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The game's actions that wait for this device's decision, with the device that wrote
    /// them. An id that is not a game here has none.
    pub async fn pending_actions(&self, game_id: Uuid) -> Result<Vec<PendingActionDto>> {
        self.blocking(move |inner| {
            let rows = inner.store.pending_actions(game_id)?;
            let names: HashMap<String, String> = inner
                .store
                .devices()?
                .into_iter()
                .filter_map(|row| row.value.map(|value| (row.device_id, value.name)))
                .collect();
            let dtos = rows.into_iter().map(|row| PendingActionDto {
                action_id: row.action.id.clone(),
                from_device_name: row
                    .from_device_id
                    .as_ref()
                    .and_then(|id| names.get(id))
                    .cloned(),
                from_device_id: row.from_device_id,
                reason: row.reason.into(),
                action: row.action,
            });
            Ok(dtos.collect())
        })
        .await
    }

    /// Lets this device run the actions with these ids. Every id must be pending
    /// (`sync.actionNotPending`), else nothing changes. Other devices are not affected.
    pub async fn accept_actions(&self, game_id: Uuid, ids: Vec<String>) -> Result<()> {
        self.decide(game_id, ids, true).await
    }

    /// Hides the actions with these ids on this device. They stay in the shared record, and
    /// stay hidden until another device changes them.
    pub async fn reject_actions(&self, game_id: Uuid, ids: Vec<String>) -> Result<()> {
        self.decide(game_id, ids, false).await
    }

    async fn decide(&self, game_id: Uuid, ids: Vec<String>, accept: bool) -> Result<()> {
        self.blocking(move |inner| {
            match accept {
                true => inner.store.accept_actions(game_id, &ids)?,
                false => inner.store.reject_actions(game_id, &ids)?,
            }
            inner.changed(game_id);
            Ok(())
        })
        .await
    }

    /// Undoes a merge of two game records on every device: the pair is never merged again.
    /// Returns the record that was merged away, now apart; `sync.notAnAlias` when `alias_id`
    /// is not merged into another.
    pub async fn split_alias(&self, alias_id: Uuid) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let survivor = inner.store.split_alias(alias_id)?;
            let game = inner
                .store
                .game(alias_id)?
                .ok_or_else(|| game_not_found(alias_id))?;
            inner.changed(alias_id);
            inner.changed(survivor);
            Ok(inner.viewed(game))
        })
        .await
    }
}

#[cfg(test)]
#[path = "sync_actions_tests.rs"]
mod tests;
