//! The `sync_remotes` table: the instances of `Remote` extensions (`protocol/v1/lapis-sync.md`
//! §5.2). A config is stored as given; the engine strips secrets before.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use lapis_domain::Dataset;
use rusqlite::{Row, Transaction, params};
use serde_json::Value;

use crate::codec::{time_from_text, time_to_text, to_sql_int};
use crate::{Result, Store, StoreError};

/// One instance.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteRow {
    pub remote_id: String,
    pub extension_id: String,
    pub name: String,
    pub datasets: Vec<Dataset>,
    /// Whether the private datasets (`identity`) may be pushed to it though it does not encrypt.
    pub sync_private_datasets: bool,
    pub config: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const COLUMNS: &str =
    "remote_id, extension_id, name, datasets, config, created_at, updated_at, sync_private";

type Raw = (String, String, String, String, String, String, String, bool);

fn raw(row: &Row<'_>) -> rusqlite::Result<Raw> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn row_from(raw: Raw) -> Result<RemoteRow> {
    let (remote_id, extension_id, name, datasets, config, created, updated, sync_private) = raw;
    // A name this build doesn't know (written by a newer one) is skipped.
    let names: Vec<String> = serde_json::from_str(&datasets)
        .map_err(|_| StoreError::corrupt("sync_remotes.datasets", &remote_id))?;
    Ok(RemoteRow {
        datasets: names.iter().filter_map(|n| Dataset::parse(n)).collect(),
        sync_private_datasets: sync_private,
        config: serde_json::from_str(&config)?,
        created_at: time_from_text("sync_remotes.created_at", &created)?,
        updated_at: time_from_text("sync_remotes.updated_at", &updated)?,
        remote_id,
        extension_id,
        name,
    })
}

fn datasets_text(datasets: &[Dataset]) -> Result<String> {
    let names: Vec<&str> = datasets.iter().map(|d| d.as_str()).collect();
    Ok(serde_json::to_string(&names)?)
}

fn changed(tx: &Transaction<'_>, sql: &str, args: &[&dyn rusqlite::ToSql], id: &str) -> Result<()> {
    if tx.execute(sql, args)? == 0 {
        return Err(not_found(id));
    }
    Ok(())
}

fn restart_if(tx: &Transaction<'_>, id: &str, restart: bool) -> Result<()> {
    if restart {
        crate::remote_state::restart_push_in(tx, id)?;
    }
    Ok(())
}

fn not_found(id: &str) -> StoreError {
    StoreError::not_found("remote", id)
}

/// Every instance, oldest first.
pub(crate) fn remotes_in(tx: &Transaction<'_>) -> Result<Vec<RemoteRow>> {
    let sql = format!("SELECT {COLUMNS} FROM sync_remotes ORDER BY created_at, remote_id");
    let rows: Vec<Raw> = tx
        .prepare(&sql)?
        .query_map([], raw)?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter().map(row_from).collect()
}

impl Store {
    /// Adds an instance.
    pub fn insert_remote(&self, row: &RemoteRow) -> Result<()> {
        let datasets = datasets_text(&row.datasets)?;
        let config = serde_json::to_string(&row.config)?;
        self.write(|tx| {
            tx.execute(
                &format!(
                    "INSERT INTO sync_remotes ({COLUMNS})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
                ),
                params![
                    row.remote_id,
                    row.extension_id,
                    row.name,
                    datasets,
                    config,
                    time_to_text(row.created_at),
                    time_to_text(row.updated_at),
                    row.sync_private_datasets,
                ],
            )?;
            Ok(())
        })
    }

    /// Every instance, oldest first.
    pub fn remotes(&self) -> Result<Vec<RemoteRow>> {
        self.read(remotes_in)
    }

    /// Instance `id`, if there is one.
    pub fn remote(&self, id: &str) -> Result<Option<RemoteRow>> {
        Ok(self.remotes()?.into_iter().find(|r| r.remote_id == id))
    }

    /// The instances of extension `extension_id` (any case), oldest first.
    pub fn remotes_of(&self, extension_id: &str) -> Result<Vec<RemoteRow>> {
        let wanted = extension_id.to_lowercase();
        let all = self.remotes()?;
        Ok(all
            .into_iter()
            .filter(|r| r.extension_id.to_lowercase() == wanted)
            .collect())
    }

    /// Replaces the config of instance `id`.
    pub fn update_remote_config(&self, id: &str, config: &Value, at: DateTime<Utc>) -> Result<()> {
        let config = serde_json::to_string(config)?;
        self.write(|tx| {
            let args: [&dyn rusqlite::ToSql; 3] = [&config, &time_to_text(at), &id];
            changed(
                tx,
                "UPDATE sync_remotes SET config = ?1, updated_at = ?2 WHERE remote_id = ?3",
                &args,
                id,
            )
        })
    }

    pub fn rename_remote(&self, id: &str, name: &str, at: DateTime<Utc>) -> Result<()> {
        self.write(|tx| {
            let args: [&dyn rusqlite::ToSql; 3] = [&name, &time_to_text(at), &id];
            changed(
                tx,
                "UPDATE sync_remotes SET name = ?1, updated_at = ?2 WHERE remote_id = ?3",
                &args,
                id,
            )
        })
    }

    /// Sets the datasets instance `id` carries. With `restart_push` the push position goes
    /// back to 0 in the same transaction, so that what the instance newly carries is pushed
    /// from the start (what it has is sent again and deduplicated there).
    pub fn set_remote_datasets(
        &self,
        id: &str,
        datasets: &[Dataset],
        at: DateTime<Utc>,
        restart_push: bool,
    ) -> Result<()> {
        let datasets = datasets_text(datasets)?;
        self.write(|tx| {
            let args: [&dyn rusqlite::ToSql; 3] = [&datasets, &time_to_text(at), &id];
            changed(
                tx,
                "UPDATE sync_remotes SET datasets = ?1, updated_at = ?2 WHERE remote_id = ?3",
                &args,
                id,
            )?;
            restart_if(tx, id, restart_push)
        })
    }

    /// Lets instance `id` carry the private datasets though it does not encrypt (or stops it).
    /// `restart` (they are newly carried) sends the push position back to 0 and forgets the
    /// pull cursor, since their ops were refused until now.
    pub fn set_remote_private_datasets(
        &self,
        id: &str,
        on: bool,
        at: DateTime<Utc>,
        restart: bool,
    ) -> Result<()> {
        self.write(|tx| {
            let args: [&dyn rusqlite::ToSql; 3] = [&on, &time_to_text(at), &id];
            changed(
                tx,
                "UPDATE sync_remotes SET sync_private = ?1, updated_at = ?2 WHERE remote_id = ?3",
                &args,
                id,
            )?;
            if restart {
                crate::remote_state::forget_cursor_in(tx, id)?;
                crate::remote_private::clear_private_skipped_in(tx, id)?;
            }
            restart_if(tx, id, restart)
        })
    }

    /// Removes instance `id` with its unpushable blobs and its state, in one transaction.
    /// Ops that came through it keep their `remote_id`, so they are never pushed back to it.
    /// Whether there was one.
    pub fn delete_remote(&self, id: &str) -> Result<bool> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM sync_remote_unpushable WHERE remote_id = ?1",
                [id],
            )?;
            tx.execute("DELETE FROM sync_remote_state WHERE remote_id = ?1", [id])?;
            Ok(tx.execute("DELETE FROM sync_remotes WHERE remote_id = ?1", [id])? > 0)
        })
    }

    /// Notes that instance `id` refused blob `hash` of `size` bytes as too large.
    pub fn mark_unpushable(
        &self,
        id: &str,
        hash: &str,
        size: u64,
        at: DateTime<Utc>,
    ) -> Result<()> {
        let size = to_sql_int("sync_remote_unpushable.size_bytes", size)?;
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO sync_remote_unpushable
                     (remote_id, hash, size_bytes, marked_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, hash, size, time_to_text(at)],
            )?;
            Ok(())
        })
    }

    /// The blobs instance `id` refused as too large.
    pub fn unpushable(&self, id: &str) -> Result<BTreeSet<String>> {
        self.read(|tx| {
            Ok(tx
                .prepare("SELECT hash FROM sync_remote_unpushable WHERE remote_id = ?1")?
                .query_map([id], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }
}

#[cfg(test)]
#[path = "remotes_tests.rs"]
mod tests;
