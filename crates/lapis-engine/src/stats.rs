//! The stats games report over IPC (`statsUpdated`), as stored.

use lapis_domain::GameStat;
use uuid::Uuid;

use crate::library_error::game_not_found;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The latest value of each stat the game reported, by platform, then name.
    pub async fn game_stats(&self, id: Uuid) -> Result<Vec<GameStat>> {
        self.blocking(move |inner| {
            if inner.store.game(id)?.is_none() {
                return Err(game_not_found(id).into());
            }
            Ok(inner.store.game_stats(id)?)
        })
        .await
    }
}
