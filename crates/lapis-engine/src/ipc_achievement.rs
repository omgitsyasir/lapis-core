//! What a game is told about an achievement, from the records and the media folder alone.

use std::fs;
use std::path::{Component, Path, absolute};

use lapis_domain::{AchievementDefinition, AchievementRarity, ArtworkImage};
use lapis_rpc::types::AchievementDetails;
use uuid::Uuid;

use crate::engine::Inner;
use crate::{LapisEngine, Result};

pub(crate) const MAX_NAME_BYTES: usize = 256;
const MAX_DESCRIPTION_BYTES: usize = 1024;
const MAX_PATH_BYTES: usize = 4096;

/// Nothing is known of an achievement without a definition, or one that can't be read now.
pub(crate) async fn details(
    engine: LapisEngine,
    game_id: Uuid,
    api_name: String,
) -> AchievementDetails {
    let looked_up = engine.blocking(move |inner| look_up(inner, game_id, &api_name));
    looked_up.await.unwrap_or_default()
}

fn look_up(inner: &Inner, game_id: Uuid, api_name: &str) -> Result<AchievementDetails> {
    let definition = inner.store.achievement_definition(game_id, api_name)?;
    Ok(definition.map_or_else(Default::default, |d| describe(&d, &inner.media_root())))
}

pub(crate) fn describe(
    definition: &AchievementDefinition,
    media_root: &Path,
) -> AchievementDetails {
    AchievementDetails {
        name: clipped(&definition.name, MAX_NAME_BYTES),
        description: definition
            .description
            .as_deref()
            .and_then(|text| clipped(text, MAX_DESCRIPTION_BYTES)),
        rarity: definition.rarity().map(|rarity| spelled(rarity).to_owned()),
        icon_path: definition
            .icon
            .as_ref()
            .and_then(|icon| cached(icon, media_root)),
    }
}

/// At most `limit` bytes, cut between characters; `None` when empty.
pub(crate) fn clipped(text: &str, limit: usize) -> Option<String> {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Some(text[..end].to_owned()).filter(|text| !text.is_empty())
}

/// As serde writes it, which is what games read.
fn spelled(rarity: AchievementRarity) -> &'static str {
    match rarity {
        AchievementRarity::Common => "Common",
        AchievementRarity::Uncommon => "Uncommon",
        AchievementRarity::Rare => "Rare",
        AchievementRarity::UltraRare => "UltraRare",
    }
}

/// The icon's cached file as an absolute path, if it really is a file under `media_root`.
fn cached(icon: &ArtworkImage, media_root: &Path) -> Option<String> {
    let relative = Path::new(icon.thumb_path.as_ref().or(icon.local_path.as_ref())?);
    let plain = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !plain {
        return None;
    }
    let file = absolute(media_root.join(relative)).ok()?;
    if !fs::symlink_metadata(&file).ok()?.is_file() {
        return None;
    }
    // A linked folder on the way would lead elsewhere.
    let inside = fs::canonicalize(&file)
        .ok()?
        .starts_with(fs::canonicalize(media_root).ok()?);
    let path = file.into_os_string().into_string().ok()?;
    Some(path).filter(|path| inside && path.len() <= MAX_PATH_BYTES)
}

#[cfg(test)]
#[path = "ipc_achievement_tests.rs"]
mod tests;
