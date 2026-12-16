//! User media overrides as the store sees them: sizes for the blob references they travel as,
//! and the list the engine adopts into the blob store (`protocol/v1/lapis-sync.md` §4).

use std::collections::{BTreeMap, BTreeSet};

use lapis_domain::UserDetails;
use rusqlite::Transaction;
use uuid::Uuid;

use crate::codec::uuid_from_text;
use crate::{Result, Store};

impl Store {
    /// Fills the `sizeBytes` of every `Local` override whose path is in `sizes` and has none,
    /// in every stored record. The record is written like any edit, so its ops change from a
    /// local path to a blob reference. Returns whether any record changed.
    pub fn set_media_sizes(&self, sizes: &BTreeMap<String, u64>) -> Result<bool> {
        let games: BTreeSet<Uuid> = self
            .local_media()?
            .into_iter()
            .filter(|(_, path, size)| size.is_none() && sizes.contains_key(path))
            .map(|(id, ..)| id)
            .collect();
        let mut changed = false;
        for id in games {
            self.edit_game(id, |game| {
                changed |= game.user.fill_media_sizes(sizes);
                Ok(())
            })?;
        }
        Ok(changed)
    }

    /// Every `Local` override of every stored record: the game, its path under the media
    /// folder and its size when known.
    pub fn local_media(&self) -> Result<Vec<(Uuid, String, Option<u64>)>> {
        self.read(local_media_in)
    }
}

pub(crate) fn local_media_in(tx: &Transaction<'_>) -> Result<Vec<(Uuid, String, Option<u64>)>> {
    let mut statement =
        tx.prepare("SELECT id, json_extract(document, '$.user') FROM game_records ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (id, user) = row?;
        let Some(user) = user else { continue };
        let user: UserDetails = serde_json::from_str(&user)?;
        let id = uuid_from_text("game_records.id", &id)?;
        for (path, size) in user.local_media() {
            found.push((id, path.to_owned(), size));
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "media_rows_tests.rs"]
mod tests;
