//! Uninstalling a game, and naming the caches an uninstall may take.

use std::sync::Arc;

use lapis_domain::{
    GameEntity, Runtime, SavePathKind, SavePathRule, UninstallCategory, UninstallOptions,
    UninstallPlan, UninstallReport, cache_paths_key,
};
use lapis_launch::clear_exe_cache;
use lapis_saves::{ResolveContext, StoreUsers, resolve_rules};
use lapis_store::StoreError;
use uuid::Uuid;

use crate::editing::check_save_paths;
use crate::engine::Inner;
use crate::error::LibraryError;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// What [`uninstall_game`](Self::uninstall_game) would delete and keep now. Changes
    /// nothing.
    pub async fn uninstall_plan(
        &self,
        game_id: Uuid,
        options: UninstallOptions,
    ) -> Result<UninstallPlan> {
        self.run(|inner| async move { Ok(inner.launcher.uninstall_plan(game_id, options).await?) })
            .await
    }

    /// Removes what `options` asks for. Saves that are about to go are recorded in the save
    /// history first. When the install folder or the record goes, so does what the
    /// executable processor cached for the game (only the folder its last run recorded).
    pub async fn uninstall_game(
        &self,
        game_id: Uuid,
        options: UninstallOptions,
    ) -> Result<UninstallReport> {
        self.run(|inner| async move {
            let cached = {
                let inner = Arc::clone(&inner);
                crate::blocking_count::spawn(move || inner.recorded_exe_cache(game_id)).await?
            };
            let done = inner.launcher.uninstall(game_id, options).await;
            if let (Ok(report), Some(cached)) = (&done, cached) {
                let files = report
                    .removed
                    .iter()
                    .any(|item| item.category == UninstallCategory::Files);
                if files || report.record_removed {
                    let removed = report.record_removed;
                    let inner = Arc::clone(&inner);
                    crate::blocking_count::spawn(move || {
                        inner.drop_exe_cache(game_id, &cached, removed)
                    })
                    .await?;
                }
            }
            // A failed uninstall may have changed the game too.
            inner.changed(game_id);
            Ok(done?)
        })
        .await
    }

    /// Replaces the folders an uninstall's `caches` option deletes; none removes them.
    pub async fn set_cache_paths(&self, game_id: Uuid, rules: Vec<SavePathRule>) -> Result<()> {
        self.blocking(move |inner| {
            let game = inner.known(game_id)?;
            let key = cache_paths_key(game_id);
            if rules.is_empty() {
                inner.store.remove_setting(&key)?;
            } else {
                inner.check_cache_paths(&game, &rules)?;
                inner.store.set_setting(&key, &rules)?;
            }
            Ok(())
        })
        .await
    }

    pub async fn cache_paths(&self, game_id: Uuid) -> Result<Vec<SavePathRule>> {
        self.blocking(move |inner| {
            inner.known(game_id)?;
            let rules = inner.store.setting(&cache_paths_key(game_id))?;
            Ok(rules.unwrap_or_default())
        })
        .await
    }
}

impl Inner {
    /// The hash and tool of the cache folder the game's last processor run recorded.
    fn recorded_exe_cache(&self, id: Uuid) -> Option<(String, String)> {
        let game = self.store.game(id).ok()??;
        let record = game.processor.record?;
        Some((record.source_sha256, record.tool_id))
    }

    /// Deletes that folder, and unless the record is going too, forgets the run. Best
    /// effort: an uninstall that has happened is not undone by a cache that stays.
    fn drop_exe_cache(&self, id: Uuid, (sha, tool): &(String, String), record_removed: bool) {
        let _ = clear_exe_cache(&self.data_dir, sha, tool);
        if !record_removed {
            let forget = |game: &mut GameEntity| {
                game.processor.record = None;
                game.processor.refresh_status();
                Ok(())
            };
            let _ = self.store.edit_game(id, forget);
        }
    }

    fn known(&self, id: Uuid) -> Result<GameEntity> {
        let game = self.store.game(id)?;
        Ok(game.ok_or_else(|| StoreError::NotFound {
            entity: "game",
            id: id.to_string(),
        })?)
    }

    /// A cache is deleted whole, so its path has to name a folder of the game's own.
    fn check_cache_paths(&self, game: &GameEntity, rules: &[SavePathRule]) -> Result<()> {
        let invalid = |path: &str| LibraryError::InvalidCachePath(path.to_owned());
        for rule in rules {
            let usable = check_save_paths(std::slice::from_ref(rule)).is_ok()
                && rule.kind == SavePathKind::File
                && !rule.is_regex
                && !rule.path.contains(['*', '?'])
                && names_a_folder(&rule.path);
            if !usable {
                return Err(invalid(&rule.path).into());
            }
        }
        let Some(install_dir) = game
            .install_dir
            .clone()
            .filter(|_| game.is_installed_here())
        else {
            return Ok(());
        };
        let context = ResolveContext {
            env: self.host.clone(),
            runtime: Runtime::Native,
            install_dir,
            prefix: None,
            users: StoreUsers::default(),
        };
        let resolution = resolve_rules(&context, rules)?;
        match resolution.locations.iter().find(|l| l.broad) {
            Some(location) => Err(invalid(&location.rule).into()),
            None => Ok(()),
        }
    }
}

/// Whether the path has a part that is not a variable, a drive or a root.
fn names_a_folder(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| {
        let variable = part == "~"
            || part.starts_with('$')
            || (part.starts_with('{') && part.ends_with('}'))
            || (part.len() > 1 && part.starts_with('%') && part.ends_with('%'));
        let drive = part.len() == 2 && part.ends_with(':');
        !(part.is_empty() || part == "." || variable || drive)
    })
}

#[cfg(test)]
#[path = "uninstall_tests.rs"]
mod tests;
