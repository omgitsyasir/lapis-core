//! What the paths of a running game resolve against, for readers outside the launcher.

use lapis_saves::ResolveContext;
use uuid::Uuid;

use crate::estimate::run_context;
use crate::{GameLauncher, Result};

impl GameLauncher {
    /// The context the game's open run resolves paths against (its runtime, prefix and
    /// store users); `None` when it has no open run or no install folder.
    pub async fn run_context(&self, game_id: Uuid) -> Result<Option<ResolveContext>> {
        self.engine
            .blocking(move |e| {
                let Some(record) = e.open_record(game_id)? else {
                    return Ok(None);
                };
                let Some(game) = e.store.game(game_id)? else {
                    return Ok(None);
                };
                let context = run_context(&e.config.host, &game, record);
                Ok(context.map(|(context, _)| context))
            })
            .await
    }
}

#[cfg(test)]
#[path = "run_context_tests.rs"]
mod tests;
