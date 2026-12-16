//! Where a game's config files are: the rules and a dry run of one rule.

use std::sync::Arc;

use lapis_domain::{ConfigPathRule, GameEntity};
use lapis_saves::match_source_files;
use lapis_store::StoreError;
use uuid::Uuid;

use crate::achievement_ingest_read::native_context;
use crate::config_rules::check_config_paths;
use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library_error::game_not_found;
use crate::{ConfigPathTest, LapisEngine, Result};

impl LapisEngine {
    /// Replaces the game's config path rules. Refused while the game runs or a restore of
    /// its saves is unfinished: snapshotted rules decide what a snapshot holds.
    pub async fn set_config_paths(
        &self,
        id: Uuid,
        rules: Vec<ConfigPathRule>,
    ) -> Result<GameEntity> {
        self.blocking(move |inner| {
            check_config_paths(&rules)?;
            let marker = inner.restore_marker(id);
            let (pending, game) = inner.store.edit_game(id, move |game| {
                if game.state.is_running() {
                    return Err(StoreError::AlreadyRunning(id));
                }
                // New rules would strand the restore, whose targets came from the old ones.
                let pending = marker.try_exists()?;
                if !pending {
                    game.config_paths = rules;
                }
                Ok(pending)
            })?;
            if pending {
                return Err(LibraryError::RestorePending(id).into());
            }
            inner.changed(id);
            Ok(inner.viewed(game))
        })
        .await
    }

    /// What `rule` names for the game now, resolved as its open run does (or natively when
    /// it isn't running). Records nothing and sends no event.
    pub async fn test_config_path(&self, id: Uuid, rule: ConfigPathRule) -> Result<ConfigPathTest> {
        check_config_paths(std::slice::from_ref(&rule))?;
        self.run(move |inner| async move {
            let context = inner.launcher.run_context(id).await?;
            let work = move || dry_run(&inner, id, &rule, context);
            crate::blocking_count::spawn(work).await?
        })
        .await
    }
}

fn dry_run(
    inner: &Arc<Inner>,
    id: Uuid,
    rule: &ConfigPathRule,
    context: Option<lapis_saves::ResolveContext>,
) -> Result<ConfigPathTest> {
    let game = inner.store.game(id)?.ok_or_else(|| game_not_found(id))?;
    let context = context.unwrap_or_else(|| native_context(inner, &game));
    // A variable this device doesn't have matches nothing.
    let mut matched_files = match_source_files(&context, &rule.path).unwrap_or_default();
    matched_files.sort();
    let total_bytes = matched_files
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .fold(0u64, |total, m| total.saturating_add(m.len()));
    Ok(ConfigPathTest {
        matched_files,
        total_bytes,
    })
}

#[cfg(test)]
#[path = "config_paths_tests.rs"]
mod tests;
