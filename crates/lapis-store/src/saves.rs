//! The `save_lineage` table: append-only, but for the player's labels.

use lapis_domain::SaveLineageEntry;
use rusqlite::{OptionalExtension, Row, ToSql, Transaction, params};
use uuid::Uuid;

use crate::codec::{time_from_text, time_to_text, uuid_from_text};
use crate::save_ops::label_ops_in;
use crate::{Result, Store, StoreError};

const NEWEST_FIRST: &str = "WHERE game_id = ?1 ORDER BY recorded_at DESC, seq DESC";
pub(crate) const DEVICE_NEWEST_FIRST: &str =
    "WHERE game_id = ?1 AND device_id IS ?2 ORDER BY recorded_at DESC, seq DESC";

/// Appends the entry unless the latest one from the same device already has its save id;
/// the new row's `seq` when it was added.
pub(crate) fn insert_save_in(
    tx: &Transaction<'_>,
    entry: &SaveLineageEntry,
) -> Result<Option<i64>> {
    let head: Option<String> = tx
        .query_row(
            &format!("SELECT save_id FROM save_lineage {DEVICE_NEWEST_FIRST} LIMIT 1"),
            params![entry.game_id.to_string(), entry.device_id],
            |row| row.get(0),
        )
        .optional()?;
    if head.as_deref() == Some(entry.save_id.as_str()) {
        return Ok(None);
    }
    insert_row_in(tx, entry).map(Some)
}

/// Appends the entry whatever the device's head is; its `seq`.
pub(crate) fn insert_row_in(tx: &Transaction<'_>, entry: &SaveLineageEntry) -> Result<i64> {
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
    Ok(tx.last_insert_rowid())
}

impl Store {
    /// Appends the entry unless the latest one from the same device already has its save id.
    /// Returns whether it was added. An entry without a label takes the one its save already
    /// has.
    pub fn append_save(&self, entry: &SaveLineageEntry) -> Result<bool> {
        self.write(|tx| Ok(insert_save_in(tx, entry)?.is_some()))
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
            label_ops_in(tx, &game_id.to_string(), save_id, label)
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

pub(crate) fn read_entry(row: &Row<'_>) -> Result<SaveLineageEntry> {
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
#[path = "saves_tests.rs"]
mod tests;
