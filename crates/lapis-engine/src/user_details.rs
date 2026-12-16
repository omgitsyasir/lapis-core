//! The player's own overrides of a game, and its title.

use std::path::Path;
use std::sync::PoisonError;

use chrono::Utc;
use lapis_domain::{GameEntity, MediaOverride, UserDetails, UserDetailsError, check_title};
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library_error::game_not_found;
use crate::media;
use crate::user_media::{Media, Slot, is_stored, pending};
use crate::{LapisEngine, Result, UserDetailsInput};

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

fn replace(inner: &Inner, id: Uuid, input: UserDetailsInput) -> Result<GameEntity> {
    let (details, inputs) = input.split();
    let details = details.normalized();
    let media = Media::new(inputs)?;
    // The whole value is checked before any file is copied; a file stands for its copy.
    let mut preview = details.clone();
    let built = media.build(&mut |_, slot| Ok(pending(slot)))?;
    built.install(&mut preview, &UserDetails::default());
    preview
        .normalized()
        .check(Utc::now())
        .map_err(LibraryError::from)?;

    // Or one call could remove the files another has copied and not yet recorded.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(current) = inner.store.game(id)? else {
        return Err(game_not_found(id).into());
    };
    let folder = inner.media_root().join(id.to_string()).join(USER_FOLDER);
    let prefix = format!("{id}/{USER_FOLDER}");
    let result = write(
        inner,
        id,
        (&folder, &prefix),
        (details, &media),
        &current.user,
    );
    prune(inner, id, &folder);
    let game = result?;
    inner.changed(id);
    Ok(inner.viewed(game))
}

fn write(
    inner: &Inner,
    id: Uuid,
    (folder, prefix): (&Path, &str),
    (mut details, media): (UserDetails, &Media),
    current: &UserDetails,
) -> Result<GameEntity> {
    let built = media.build(&mut |field, slot| {
        Ok(match slot {
            Slot::File(source) => {
                let (path, size) = media::keep_user(&inner.data_dir, folder, prefix, source)?;
                Some(MediaOverride::Local {
                    path,
                    size_bytes: Some(size),
                })
            }
            Slot::Stored(path) if !is_stored(current, path) => {
                let reason = "it names a copy the game doesn't hold";
                return Err(LibraryError::from(UserDetailsError {
                    field: field.to_owned(),
                    reason,
                })
                .into());
            }
            Slot::Stored(path) => {
                let size = current.local_media();
                let size = size.iter().find(|(held, _)| held == path);
                Some(MediaOverride::Local {
                    path: path.clone(),
                    size_bytes: size.and_then(|(_, size)| *size),
                })
            }
            other => pending(other),
        })
    })?;
    let ((), game) = inner.store.edit_game(id, move |game| {
        built.install(&mut details, &game.user);
        game.user = details.normalized();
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
