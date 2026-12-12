//! The `save_lineage` table: append-only.

use lapis_domain::SaveLineageEntry;
use rusqlite::{OptionalExtension, Row, ToSql, params};
use uuid::Uuid;

use crate::codec::{time_from_text, time_to_text, uuid_from_text};
use crate::{Result, Store};

const NEWEST_FIRST: &str = "WHERE game_id = ?1 ORDER BY recorded_at DESC, seq DESC";
const DEVICE_NEWEST_FIRST: &str =
    "WHERE game_id = ?1 AND device_id IS ?2 ORDER BY recorded_at DESC, seq DESC";

impl Store {
    /// Appends the entry unless the latest one from the same device already has its save id.
    /// Returns whether it was added.
    pub fn append_save(&self, entry: &SaveLineageEntry) -> Result<bool> {
        self.write(|tx| {
            let head: Option<String> = tx
                .query_row(
                    &format!("SELECT save_id FROM save_lineage {DEVICE_NEWEST_FIRST} LIMIT 1"),
                    params![entry.game_id.to_string(), entry.device_id],
                    |row| row.get(0),
                )
                .optional()?;
            if head.as_deref() == Some(entry.save_id.as_str()) {
                return Ok(false);
            }

            tx.execute(
                "INSERT INTO save_lineage (game_id, provider, save_id, parent_save_id,
                     device_id, saved_at, recorded_at, note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    entry.game_id.to_string(),
                    entry.provider,
                    entry.save_id,
                    entry.parent_save_id,
                    entry.device_id,
                    time_to_text(entry.saved_at),
                    time_to_text(entry.recorded_at),
                    entry.note,
                ],
            )?;
            Ok(true)
        })
    }

    /// The most recently recorded entry, from any device.
    pub fn save_head(&self, game_id: Uuid) -> Result<Option<SaveLineageEntry>> {
        Ok(self.save_history(game_id, 1)?.into_iter().next())
    }

    /// The most recently recorded entry from one device.
    pub fn save_head_for_device(
        &self,
        game_id: Uuid,
        device_id: Option<&str>,
    ) -> Result<Option<SaveLineageEntry>> {
        self.one_save(DEVICE_NEWEST_FIRST, params![game_id.to_string(), device_id])
    }

    /// The most recently recorded entry holding `save_id`.
    pub fn save_entry(&self, game_id: Uuid, save_id: &str) -> Result<Option<SaveLineageEntry>> {
        self.one_save(
            "WHERE game_id = ?1 AND save_id = ?2 ORDER BY recorded_at DESC, seq DESC",
            params![game_id.to_string(), save_id],
        )
    }

    fn one_save(&self, filter: &str, values: &[&dyn ToSql]) -> Result<Option<SaveLineageEntry>> {
        self.read(|tx| {
            tx.prepare(&format!("SELECT * FROM save_lineage {filter} LIMIT 1"))?
                .query_and_then(values, read_entry)?
                .next()
                .transpose()
        })
    }

    /// Newest first.
    pub fn save_history(&self, game_id: Uuid, limit: u32) -> Result<Vec<SaveLineageEntry>> {
        self.read(|tx| {
            tx.prepare(&format!(
                "SELECT * FROM save_lineage {NEWEST_FIRST} LIMIT ?2"
            ))?
            .query_and_then(params![game_id.to_string(), limit], read_entry)?
            .collect()
        })
    }
}

fn read_entry(row: &Row<'_>) -> Result<SaveLineageEntry> {
    let text = |column: &str| row.get::<_, String>(column);

    Ok(SaveLineageEntry {
        game_id: uuid_from_text("save_lineage.game_id", &text("game_id")?)?,
        provider: row.get("provider")?,
        save_id: row.get("save_id")?,
        parent_save_id: row.get("parent_save_id")?,
        device_id: row.get("device_id")?,
        saved_at: time_from_text("save_lineage.saved_at", &text("saved_at")?)?,
        recorded_at: time_from_text("save_lineage.recorded_at", &text("recorded_at")?)?,
        note: row.get("note")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{at, game};

    fn entry(game_id: Uuid, save_id: &str, parent: Option<&str>, second: u32) -> SaveLineageEntry {
        SaveLineageEntry {
            game_id,
            provider: "local".into(),
            save_id: save_id.into(),
            parent_save_id: parent.map(str::to_owned),
            device_id: Some("pc".into()),
            saved_at: at(second),
            recorded_at: at(second),
            note: None,
        }
    }

    #[test]
    fn appends_unless_the_head_already_has_the_save() {
        let store = Store::open_in_memory().unwrap();
        let id = store.upsert_game(&game(70)).unwrap();
        let first = entry(id, "a", None, 1);
        let second = entry(id, "b", Some("a"), 2);

        assert!(store.append_save(&first).unwrap());
        assert!(!store.append_save(&first).unwrap());
        assert!(store.append_save(&second).unwrap());

        assert_eq!(store.save_head(id).unwrap(), Some(second.clone()));
        assert_eq!(store.save_history(id, 10).unwrap(), [second, first]);
    }

    #[test]
    fn each_device_has_its_own_head() {
        let store = Store::open_in_memory().unwrap();
        let id = store.upsert_game(&game(70)).unwrap();
        let mine = entry(id, "a", None, 1);
        let other = SaveLineageEntry {
            device_id: Some("deck".into()),
            ..entry(id, "b", None, 2)
        };
        assert!(store.append_save(&mine).unwrap());
        assert!(store.append_save(&other).unwrap());

        assert!(!store.append_save(&mine).unwrap());
        assert_eq!(
            store.save_head_for_device(id, Some("pc")).unwrap(),
            Some(mine)
        );
        assert_eq!(store.save_entry(id, "b").unwrap(), Some(other));
        assert_eq!(store.save_head_for_device(id, None).unwrap(), None);
    }

    #[test]
    fn lineage_needs_a_game() {
        let store = Store::open_in_memory().unwrap();
        assert!(
            store
                .append_save(&entry(Uuid::new_v4(), "a", None, 1))
                .is_err()
        );
    }
}
