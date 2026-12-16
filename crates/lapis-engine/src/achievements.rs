//! A game's achievements: its definitions, their icon files, and the player's unlocks.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::PoisonError;

use chrono::Utc;
use lapis_domain::{
    Achievement, AchievementDefinition, AchievementProgress, ArtworkImage, ArtworkKind,
};
use lapis_store::StoreError;
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::media::{Checked, check_input, keep, prune};
use crate::{
    AchievementInput, AchievementReport, ArtworkInput, EngineEvent, LapisEngine, Result,
    UnlockResult,
};

const FOLDER: &str = "achievements";
const MAX_ACHIEVEMENTS: usize = 10_000;
const MAX_API_NAME_BYTES: usize = 256;

/// An entry with its icon files checked and not yet copied.
pub(crate) struct Entry {
    pub definition: AchievementDefinition,
    pub icon: Option<Checked>,
    pub icon_locked: Option<Checked>,
}

impl LapisEngine {
    /// Replaces the game's achievement definitions, copying the given icon files into the media
    /// folder and removing those no longer named. Unlocks are never touched.
    pub async fn set_achievements(
        &self,
        game_id: Uuid,
        achievements: Vec<AchievementInput>,
    ) -> Result<Vec<Achievement>> {
        self.blocking(move |inner| replace(inner, game_id, achievements))
            .await
    }

    /// The defined achievements in their order, with the progress of all devices.
    pub async fn achievements(&self, game_id: Uuid) -> Result<Vec<Achievement>> {
        self.blocking(move |inner| Ok(inner.store.achievements(game_id)?))
            .await
    }

    /// Records an unlock or progress on this device. [`EngineEvent::AchievementUnlocked`] is
    /// sent only the first time the achievement is unlocked anywhere.
    pub async fn unlock_achievement(
        &self,
        game_id: Uuid,
        report: AchievementReport,
    ) -> Result<UnlockResult> {
        self.blocking(move |inner| unlock(inner, game_id, report))
            .await
    }
}

fn replace(inner: &Inner, id: Uuid, inputs: Vec<AchievementInput>) -> Result<Vec<Achievement>> {
    // Or one call could remove the files another has copied and not yet recorded.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    let checked = check(inputs)?;
    if inner.store.game(id)?.is_none() {
        let id = id.to_string();
        return Err(StoreError::NotFound { entity: "game", id }.into());
    }

    let game_folder = inner.media_root().join(id.to_string());
    let definitions = copy(&game_folder, id, checked)?;

    inner.store.set_achievements(id, &definitions)?;
    prune_icons(&game_folder, &definitions);
    inner.changed(id);
    Ok(inner.store.achievements(id)?)
}

/// The definitions with their icon files under the game's media folder.
pub(crate) fn copy(
    game_folder: &Path,
    id: Uuid,
    checked: Vec<Entry>,
) -> Result<Vec<AchievementDefinition>> {
    let folder = game_folder.join(FOLDER);
    let prefix = format!("{id}/{FOLDER}");
    let one = |entry: Entry| {
        let mut definition = entry.definition;
        definition.icon = copy_icon(&folder, &prefix, entry.icon)?;
        definition.icon_locked = copy_icon(&folder, &prefix, entry.icon_locked)?;
        Ok(definition)
    };
    checked.into_iter().map(one).collect()
}

/// Removes the icon files that `definitions` no longer name.
pub(crate) fn prune_icons(game_folder: &Path, definitions: &[AchievementDefinition]) {
    // A linked game folder would lead outside the media folder.
    if fs::symlink_metadata(game_folder).is_ok_and(|m| m.is_dir()) {
        let icons = definitions.iter().flat_map(|d| [&d.icon, &d.icon_locked]);
        let paths = icons.flatten();
        let paths = paths.flat_map(|i| [&i.local_path, &i.thumb_path]);
        let folder = game_folder.join(FOLDER);
        prune(&folder, paths.flatten().map(String::as_str));
    }
}

fn copy_icon(folder: &Path, prefix: &str, icon: Option<Checked>) -> Result<Option<ArtworkImage>> {
    let Some(Checked {
        mut image,
        file,
        thumb,
    }) = icon
    else {
        return Ok(None);
    };
    let kept = |source| keep(folder, prefix, &source);
    image.local_path = file.map(kept).transpose()?;
    image.thumb_path = thumb.map(kept).transpose()?;
    Ok(Some(image))
}

/// Every entry and its icon files, so nothing is copied unless all of them pass.
pub(crate) fn check(inputs: Vec<AchievementInput>) -> Result<Vec<Entry>, LibraryError> {
    if inputs.len() > MAX_ACHIEVEMENTS {
        let reason = "it has more than 10000 entries";
        return Err(LibraryError::InvalidAchievement(reason));
    }
    let mut names = HashSet::new();
    for input in &inputs {
        check_api_name(&input.api_name)?;
        if !names.insert(input.api_name.as_str()) {
            return Err(LibraryError::InvalidAchievement("an api name is repeated"));
        }
        if input.name.trim().is_empty() {
            return Err(LibraryError::InvalidAchievement("an entry has no name"));
        }
        // `contains` is false for NaN and the infinities too.
        let percent = input.global_percent;
        if percent.is_some_and(|p| !(0.0..=100.0).contains(&p)) {
            let reason = "a global percentage is not within 0 to 100";
            return Err(LibraryError::InvalidAchievement(reason));
        }
    }
    let icon = |input: Option<ArtworkInput>| {
        input
            .map(|mut icon| {
                icon.kind = ArtworkKind::Icon;
                check_input(icon)
            })
            .transpose()
    };
    inputs
        .into_iter()
        .map(|input| {
            Ok(Entry {
                icon: icon(input.icon)?,
                icon_locked: icon(input.icon_locked)?,
                definition: AchievementDefinition {
                    api_name: input.api_name,
                    name: input.name,
                    description: input.description,
                    hidden: input.hidden,
                    global_percent: input.global_percent,
                    icon: None,
                    icon_locked: None,
                },
            })
        })
        .collect()
}

fn check_api_name(name: &str) -> Result<(), LibraryError> {
    if name.is_empty() || name.len() > MAX_API_NAME_BYTES {
        let reason = "an api name is empty or over 256 bytes";
        return Err(LibraryError::InvalidAchievement(reason));
    }
    Ok(())
}

pub(crate) fn unlock(
    inner: &Inner,
    game_id: Uuid,
    report: AchievementReport,
) -> Result<UnlockResult> {
    check_api_name(&report.api_name)?;
    if report.current.is_some() != report.max.is_some() {
        let reason = "current and max come together";
        return Err(LibraryError::InvalidAchievement(reason).into());
    }
    if report.max == Some(0) {
        return Err(LibraryError::InvalidAchievement("max is 0").into());
    }

    let partial = report.current < report.max;
    let progress = AchievementProgress {
        unlocked_at: report.unlocked_at.or_else(|| (!partial).then(Utc::now)),
        current: report.current,
        max: report.max,
    };
    let recorded =
        inner
            .store
            .record_achievement(game_id, &report.api_name, &inner.device_id, &progress)?;
    if recorded.first_unlock
        && let Some(unlocked_at) = recorded.progress.unlocked_at
    {
        inner.publish(EngineEvent::AchievementUnlocked {
            game_id,
            api_name: report.api_name,
            unlocked_at,
            source: report.source,
        });
    }
    Ok(UnlockResult {
        first_unlock: recorded.first_unlock,
        progress: recorded.progress,
    })
}

#[cfg(test)]
#[path = "achievements_tests.rs"]
mod tests;
