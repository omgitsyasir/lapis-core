//! A game's DLC list, and the header images kept for it.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::PoisonError;

use lapis_domain::{ArtworkKind, DlcEntry, GameEntity};
use lapis_store::StoreError;
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::media::{Checked, check_input, keep, prune};
use crate::{DlcInput, LapisEngine, Result};

const DLC_FOLDER: &str = "dlc";
const MAX_DLC: usize = 4096;

impl LapisEngine {
    /// Replaces the game's DLC list, copying the given header files into the media folder and
    /// removing the headers that are no longer named.
    pub async fn set_dlc(&self, id: Uuid, dlc: Vec<DlcInput>) -> Result<GameEntity> {
        self.blocking(move |inner| replace(inner, id, dlc)).await
    }
}

fn replace(inner: &Inner, id: Uuid, inputs: Vec<DlcInput>) -> Result<GameEntity> {
    // Or one call could remove the files another has copied and not yet recorded.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    let checked = check(inputs)?;
    if inner.store.game(id)?.is_none() {
        let id = id.to_string();
        return Err(StoreError::NotFound { entity: "game", id }.into());
    }

    let game_folder = inner.media_root().join(id.to_string());
    let entries = copy(&game_folder, id, checked)?;

    let ((), game) = inner.store.edit_game(id, move |game| {
        game.dlc = entries;
        Ok(())
    })?;
    prune_headers(&game_folder, &game.dlc);
    inner.changed(id);
    Ok(inner.viewed(game))
}

/// The entries with their header files under the game's media folder.
pub(crate) fn copy(
    game_folder: &Path,
    id: Uuid,
    checked: Vec<(DlcEntry, Option<Checked>)>,
) -> Result<Vec<DlcEntry>> {
    let folder = game_folder.join(DLC_FOLDER);
    let prefix = format!("{id}/{DLC_FOLDER}");
    let mut entries = Vec::with_capacity(checked.len());
    for (mut entry, header) in checked {
        if let Some(Checked {
            mut image,
            file,
            thumb,
        }) = header
        {
            let kept = |source| keep(&folder, &prefix, &source);
            image.local_path = file.map(kept).transpose()?;
            image.thumb_path = thumb.map(kept).transpose()?;
            entry.header = Some(image);
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// Removes the header files that `dlc` no longer names.
pub(crate) fn prune_headers(game_folder: &Path, dlc: &[DlcEntry]) {
    // A linked game folder would lead outside the media folder.
    if fs::symlink_metadata(game_folder).is_ok_and(|m| m.is_dir()) {
        let headers = dlc.iter().filter_map(|d| d.header.as_ref());
        let paths = headers.flat_map(|h| [&h.local_path, &h.thumb_path]);
        let folder = game_folder.join(DLC_FOLDER);
        prune(&folder, paths.flatten().map(String::as_str));
    }
}

/// Every entry and its header files, so nothing is copied unless all of them pass.
pub(crate) fn check(
    inputs: Vec<DlcInput>,
) -> Result<Vec<(DlcEntry, Option<Checked>)>, LibraryError> {
    if inputs.len() > MAX_DLC {
        return Err(LibraryError::InvalidDlc("it has more than 4096 entries"));
    }
    let mut ids = HashSet::new();
    for input in &inputs {
        if input.name.trim().is_empty() {
            return Err(LibraryError::InvalidDlc("an entry has no name"));
        }
        if input.canonical_id.as_ref().is_some_and(|c| !ids.insert(c)) {
            return Err(LibraryError::InvalidDlc("a canonical id is repeated"));
        }
    }
    inputs
        .into_iter()
        .map(|input| {
            let header = input.header.map(|mut header| {
                header.kind = ArtworkKind::Header;
                check_input(header)
            });
            let entry = DlcEntry {
                canonical_id: input.canonical_id,
                name: input.name,
                description: input.description,
                owned: input.owned,
                installed: input.installed,
                size_bytes: input.size_bytes,
                released_on: input.released_on,
                header: None,
            };
            Ok((entry, header.transpose()?))
        })
        .collect()
}

#[cfg(test)]
#[path = "dlc_tests.rs"]
mod tests;
