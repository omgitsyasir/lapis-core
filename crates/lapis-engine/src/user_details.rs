//! The player's own overrides of a game, and its title.

use std::path::Path;
use std::sync::PoisonError;

use chrono::Utc;
use lapis_domain::{GameEntity, MediaOverride, UserDetails, check_media_url, check_title};
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library_error::game_not_found;
use crate::media::{self, Source};
use crate::{LapisEngine, MediaOverrideInput, Result, UserDetailsInput};

const FIELDS: [&str; 3] = ["icon", "cover", "background"];
const USER_FOLDER: &str = "user";

impl LapisEngine {
    /// Replaces the game's user details as a whole. Images given as files are copied under
    /// `media/<id>/user/`; those no longer named are removed. A refresh never touches them.
    pub async fn set_user_details(&self, id: Uuid, input: UserDetailsInput) -> Result<GameEntity> {
        self.blocking(move |inner| replace(inner, id, input)).await
    }

    /// Renames the game. The title is edited directly, not overridden.
    pub async fn set_title(&self, id: Uuid, title: String) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let title = check_title(&title).map_err(LibraryError::from)?;
            let ((), game) = inner.store.edit_game(id, move |game| {
                game.title = title;
                Ok(())
            })?;
            inner.changed(id);
            Ok(inner.viewed(game))
        })
        .await
    }
}

/// A slot's input once checked.
enum Slot {
    Keep,
    None,
    Remote(String),
    File(Source),
}

fn replace(inner: &Inner, id: Uuid, input: UserDetailsInput) -> Result<GameEntity> {
    let (details, media_inputs) = input.split();
    let details = details.normalized();
    details.check(Utc::now()).map_err(LibraryError::from)?;
    let [icon, cover, background] = media_inputs;
    let mut slots = Vec::with_capacity(FIELDS.len());
    for (field, input) in FIELDS.into_iter().zip([icon, cover, background]) {
        slots.push(check_slot(field, input)?);
    }

    // Or one call could remove the files another has copied and not yet recorded.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    if inner.store.game(id)?.is_none() {
        return Err(game_not_found(id).into());
    }
    let folder = inner.media_root().join(id.to_string()).join(USER_FOLDER);
    let prefix = format!("{id}/{USER_FOLDER}");
    let result = write(inner, id, &folder, &prefix, details, slots);
    prune(inner, id, &folder);
    let game = result?;
    inner.changed(id);
    Ok(inner.viewed(game))
}

fn check_slot(field: &str, input: Option<MediaOverrideInput>) -> Result<Slot> {
    Ok(match input {
        None => Slot::None,
        Some(MediaOverrideInput::Keep) => Slot::Keep,
        Some(MediaOverrideInput::Url { url }) => {
            check_media_url(field, &url).map_err(LibraryError::from)?;
            Slot::Remote(url)
        }
        Some(MediaOverrideInput::File { source }) => Slot::File(media::source(source, false)?),
    })
}

fn write(
    inner: &Inner,
    id: Uuid,
    folder: &Path,
    prefix: &str,
    mut details: UserDetails,
    slots: Vec<Slot>,
) -> Result<GameEntity> {
    let mut copied = Vec::with_capacity(slots.len());
    for slot in &slots {
        copied.push(match slot {
            Slot::File(source) => Some(MediaOverride::Local {
                path: media::keep(folder, prefix, source)?,
            }),
            Slot::Remote(url) => Some(MediaOverride::Remote { url: url.clone() }),
            Slot::Keep | Slot::None => None,
        });
    }
    let ((), game) = inner.store.edit_game(id, move |game| {
        let current = [&game.user.icon, &game.user.cover, &game.user.background];
        let mut chosen = Vec::with_capacity(slots.len());
        for ((slot, new), old) in slots.iter().zip(copied).zip(current) {
            chosen.push(match slot {
                Slot::Keep => old.clone(),
                _ => new,
            });
        }
        let mut chosen = chosen.into_iter();
        details.icon = chosen.next().flatten();
        details.cover = chosen.next().flatten();
        details.background = chosen.next().flatten();
        game.user = details;
        Ok(())
    })?;
    Ok(game)
}

/// Removes the copies the record no longer names, also after a failed write. A record that
/// can't be read leaves the files where they are.
fn prune(inner: &Inner, id: Uuid, folder: &Path) {
    if let Ok(Some(game)) = inner.store.game(id) {
        media::prune(folder, game.user.local_media_paths());
    }
}

#[cfg(test)]
#[path = "user_details_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "user_details_refresh_tests.rs"]
mod refresh_tests;
