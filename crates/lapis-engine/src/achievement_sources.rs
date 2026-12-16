//! Where a game's achievement files are: the rules, the formats a host can pick from, and a
//! dry run of one rule.

use std::sync::Arc;

use lapis_domain::{AchievementSource, GameEntity};
use lapis_saves::match_source_files;
use uuid::Uuid;

use crate::achievement_ingest_read::{UNREADABLE, native_context, read_file};
use crate::achievement_rules::check_achievement_sources;
use crate::engine::Inner;
use crate::library_error::game_not_found;
use crate::{AchievementFormatDto, AchievementSourceTest, LapisEngine, Result, SourceTestError};

impl LapisEngine {
    /// Replaces the game's achievement source rules. Allowed while it runs: the watcher reads
    /// them afresh on every poll.
    pub async fn set_achievement_sources(
        &self,
        id: Uuid,
        rules: Vec<AchievementSource>,
    ) -> Result<GameEntity> {
        self.blocking(move |inner| {
            check_achievement_sources(&rules)?;
            let ((), game) = inner.store.edit_game(id, move |game| {
                game.achievement_sources = rules;
                Ok(())
            })?;
            inner.changed(id);
            Ok(inner.viewed(game))
        })
        .await
    }

    /// The built-in achievement file formats, in a fixed order.
    pub fn achievement_formats(&self) -> Vec<AchievementFormatDto> {
        let parsers = lapis_saves::achievement_parsers().iter();
        parsers
            .map(|parser| AchievementFormatDto {
                id: parser.id().to_owned(),
                display_name: parser.display_name().to_owned(),
                default_paths: parser
                    .default_paths()
                    .iter()
                    .map(|p| (*p).to_owned())
                    .collect(),
            })
            .collect()
    }

    /// What `rule` would read for the game now, resolved as its open run does (or natively
    /// when it isn't running). Records nothing and sends no event.
    pub async fn test_achievement_source(
        &self,
        id: Uuid,
        rule: AchievementSource,
    ) -> Result<AchievementSourceTest> {
        check_achievement_sources(std::slice::from_ref(&rule))?;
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
    rule: &AchievementSource,
    context: Option<lapis_saves::ResolveContext>,
) -> Result<AchievementSourceTest> {
    let game = inner.store.game(id)?.ok_or_else(|| game_not_found(id))?;
    let mut test = AchievementSourceTest::default();
    // Checked above, so it is there.
    let Some(parser) = lapis_saves::achievement_parser(&rule.format) else {
        return Ok(test);
    };
    let context = context.unwrap_or_else(|| native_context(inner, &game));
    // A variable this device doesn't have matches nothing.
    test.matched_files = match_source_files(&context, &rule.path).unwrap_or_default();
    for path in &test.matched_files {
        match read_file(path, parser) {
            Ok(unlocks) => {
                let unlocked = unlocks.iter().filter(|u| u.unlocked).count();
                test.parsed = test.parsed.saturating_add(count(unlocks.len()));
                test.unlocked = test.unlocked.saturating_add(count(unlocked));
            }
            Err(reason) if test.error.is_none() => {
                test.error = Some(SourceTestError {
                    code: UNREADABLE.to_owned(),
                    message: format!("{}: {reason}", path.display()),
                });
            }
            Err(_) => {}
        }
    }
    Ok(test)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "achievement_sources_tests.rs"]
mod tests;
