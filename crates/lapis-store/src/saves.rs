//! The `save_lineage` table: append-only, but for the player's labels.

use lapis_domain::SaveLineageEntry;
use rusqlite::{OptionalExtension, Row, ToSql, params};
use uuid::Uuid;

use crate::codec::{time_from_text, time_to_text, uuid_from_text};
use crate::{Result, Store, StoreError};

const NEWEST_FIRST: &str = "WHERE game_id = ?1 ORDER BY recorded_at DESC, seq DESC";
const DEVICE_NEWEST_FIRST: &str =
    "WHERE game_id = ?1 AND device_id IS ?2 ORDER BY recorded_at DESC, seq DESC";

impl Store {
    /// Appends the entry unless the latest one from the same device already has its save id.
    /// Returns whether it was added. An entry without a label takes the one its save already
    /// has.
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
                     device_id, saved_at, recorded_at, note, label, size_bytes, conflict, reason)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                     COALESCE(?9, (SELECT label FROM save_lineage
                         WHERE game_id = ?1 AND save_id = ?3 AND label IS NOT NULL
                         ORDER BY recorded_at DESC, seq DESC LIMIT 1)),
                     ?10, ?11,
                     COALESCE(?12, (SELECT reason FROM save_lineage
                         WHERE game_id = ?1 AND save_id = ?3 AND reason IS NOT NULL
                         ORDER BY recorded_at DESC, seq DESC LIMIT 1)))",
                params![
                    entry.game_id.to_string(),
                    entry.provider,
                    entry.save_id,
                    entry.parent_save_id,
                    entry.device_id,
                    time_to_text(entry.saved_at),
                    time_to_text(entry.recorded_at),
                    entry.note,
                    entry.label,
                    entry
                        .size_bytes
                        .map(|s| i64::try_from(s).unwrap_or(i64::MAX)),
                    entry.conflict,
                    entry.reason,
                ],
            )?;
            Ok(true)
        })
    }

    /// Names a save, on every entry holding it; `None` takes the name away.
    pub fn set_save_label(&self, game_id: Uuid, save_id: &str, label: Option<&str>) -> Result<()> {
        self.write(|tx| {
            let updated = tx.execute(
                "UPDATE save_lineage SET label = ?3 WHERE game_id = ?1 AND save_id = ?2",
                params![game_id.to_string(), save_id, label],
            )?;
            if updated == 0 {
                return Err(StoreError::NotFound {
                    entity: "save",
                    id: save_id.to_owned(),
                });
            }
            Ok(())
        })
    }

    /// Says why a save was pinned (like `preUpdate`), on every entry holding it; `None`
    /// takes the reason away.
    pub fn set_save_reason(
        &self,
        game_id: Uuid,
        save_id: &str,
        reason: Option<&str>,
    ) -> Result<()> {
        self.write(|tx| {
            let updated = tx.execute(
                "UPDATE save_lineage SET reason = ?3 WHERE game_id = ?1 AND save_id = ?2",
                params![game_id.to_string(), save_id, reason],
            )?;
            if updated == 0 {
                return Err(StoreError::NotFound {
                    entity: "save",
                    id: save_id.to_owned(),
                });
            }
            Ok(())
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
        label: row.get("label")?,
        size_bytes: row
            .get::<_, Option<i64>>("size_bytes")?
            .and_then(|s| u64::try_from(s).ok()),
        conflict: row.get("conflict")?,
        reason: row.get("reason")?,
        categories: Vec::new(),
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
            ..Default::default()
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
    fn a_label_names_every_entry_of_a_save_and_outlasts_a_restore() {
        let store = Store::open_in_memory().unwrap();
        let id = store.upsert_game(&game(70)).unwrap();
        let sized = SaveLineageEntry {
            size_bytes: Some(9),
            conflict: true,
            ..entry(id, "a", None, 1)
        };
        store.append_save(&sized).unwrap();
        assert_eq!(store.save_head(id).unwrap(), Some(sized));

        store.set_save_label(id, "a", Some("boss")).unwrap();
        store.append_save(&entry(id, "b", Some("a"), 2)).unwrap();
        store.append_save(&entry(id, "a", Some("b"), 3)).unwrap();
        let labels = || -> Vec<Option<String>> {
            let history = store.save_history(id, 10).unwrap();
            history.into_iter().map(|e| e.label).collect()
        };
        let boss = Some("boss".to_owned());
        assert_eq!(labels(), [boss.clone(), None, boss]);

        store.set_save_label(id, "a", None).unwrap();
        assert_eq!(labels(), [None, None, None]);
        assert!(matches!(
            store.set_save_label(id, "missing", Some("x")),
            Err(StoreError::NotFound { entity: "save", .. })
        ));
    }

    #[test]
    fn a_reason_is_set_carried_and_cleared() {
        let store = Store::open_in_memory().unwrap();
        let id = store.upsert_game(&game(70)).unwrap();
        store.append_save(&entry(id, "a", None, 1)).unwrap();
        store.set_save_reason(id, "a", Some("preUpdate")).unwrap();
        store.append_save(&entry(id, "b", Some("a"), 2)).unwrap();
        store.append_save(&entry(id, "a", Some("b"), 3)).unwrap();

        let reasons: Vec<Option<String>> = store
            .save_history(id, 10)
            .unwrap()
            .into_iter()
            .map(|e| e.reason)
            .collect();
        let pre = Some("preUpdate".to_owned());
        assert_eq!(reasons, [pre.clone(), None, pre]);

        store.set_save_reason(id, "a", None).unwrap();
        assert_eq!(store.save_entry(id, "a").unwrap().unwrap().reason, None);
        assert!(matches!(
            store.set_save_reason(id, "missing", Some("x")),
            Err(StoreError::NotFound { entity: "save", .. })
        ));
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
