//! The `uninstalls` table: one row for each game being uninstalled, which claims it. While it
//! is there the game can't be launched, transferred to, adopted or edited.

use chrono::Utc;
use lapis_domain::{GameEntity, GameState, SettingName};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::achievements::forget_achievement_icons;
use crate::codec::{time_to_text, uuid_from_text};
use crate::editing::owning_jobs;
use crate::folders::{folder_key, overlaps};
use crate::games::{game_in, upsert_game_in};
use crate::op_emit::game_tombstone_in;
use crate::transfers::{SELECT, read_job, write_job};
use crate::{Result, Store, StoreError};

/// What [`Store::finish_uninstall`] does to the records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UninstallFinish {
    pub remove_record: bool,
    /// Whose save history goes.
    pub lineage_provider: Option<String>,
    /// Settings to remove.
    pub settings: Vec<SettingName>,
    /// Whether a kept record forgets its cached achievement icons.
    pub forget_media: bool,
}

impl Store {
    /// The game, if nothing stands in the way of uninstalling it.
    pub fn uninstall_ready(&self, id: Uuid) -> Result<GameEntity> {
        self.read(|tx| ready_in(tx, id))
    }

    /// [`uninstall_ready`](Self::uninstall_ready) and the claim, in one write transaction.
    pub fn claim_uninstall<T: Serialize>(&self, id: Uuid, journal: &T) -> Result<GameEntity> {
        let json = serde_json::to_string(journal)?;
        self.write(|tx| {
            let game = ready_in(tx, id)?;
            tx.execute(
                "INSERT INTO uninstalls (game_id, document, started_at) VALUES (?1, ?2, ?3)",
                params![id.to_string(), json, time_to_text(Utc::now())],
            )?;
            Ok(game)
        })
    }

    /// Replaces the journal of a claimed game.
    pub fn save_uninstall<T: Serialize>(&self, id: Uuid, journal: &T) -> Result<()> {
        let json = serde_json::to_string(journal)?;
        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE uninstalls SET document = ?2 WHERE game_id = ?1",
                params![id.to_string(), json],
            )?;
            if changed == 0 {
                return Err(StoreError::not_found("uninstall", id));
            }
            Ok(())
        })
    }

    /// Every claimed game with its journal, oldest first.
    pub fn uninstalls<T: DeserializeOwned>(&self) -> Result<Vec<(Uuid, T)>> {
        self.read(|tx| {
            let mut statement =
                tx.prepare("SELECT game_id, document FROM uninstalls ORDER BY started_at")?;
            let rows = statement.query_and_then([], |row| {
                let id = uuid_from_text("uninstalls.game_id", &row.get::<_, String>(0)?)?;
                Ok((id, serde_json::from_str(&row.get::<_, String>(1)?)?))
            })?;
            rows.collect()
        })
    }

    pub fn release_uninstall(&self, id: Uuid) -> Result<()> {
        self.write(|tx| release_in(tx, id))
    }

    /// Gives up: releases the game, and with `broken_detail` marks it `Broken` where its state
    /// allows that.
    pub fn fail_uninstall(&self, id: Uuid, broken_detail: Option<&str>) -> Result<()> {
        self.write(|tx| {
            if let Some(detail) = broken_detail
                && let Some(mut game) = game_in(tx, "WHERE id = ?1", &id.to_string())?
                && game.state.can_become(GameState::Broken)
            {
                game.transition_to(GameState::Broken)?;
                game.state_detail = Some(detail.to_owned());
                upsert_game_in(tx, &game)?;
            }
            release_in(tx, id)
        })
    }

    /// Whether `path` is, holds or lies in another game's install folder or the destination of
    /// another game's transfer that still owns files, as written or where it really is.
    pub fn overlaps_other_game(&self, id: Uuid, path: &str) -> Result<bool> {
        let wanted = folder_key(path);
        self.write_resolving(|tx, paths| {
            let installs: Vec<String> = tx
                .prepare(
                    "SELECT install_dir FROM device_installs
                 WHERE install_dir <> '' AND game_id <> ?1",
                )?
                .query_map([id.to_string()], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let destinations = owning_jobs(tx)?
                .into_iter()
                .filter(|job| job.game_id != Some(id))
                .filter_map(|job| job.destination);
            let taken: Vec<String> = installs.into_iter().chain(destinations).collect();
            let written = taken
                .iter()
                .any(|other| overlaps(&wanted, &folder_key(other)));
            Ok(written || paths.overlaps_any(path, taken.iter().map(String::as_str)))
        })
    }

    /// Records the end of an uninstall and drops its journal, in one transaction. The record is
    /// deleted, or changed by `edit` and no longer removable by discarding an old transfer.
    pub fn finish_uninstall(
        &self,
        id: Uuid,
        finish: &UninstallFinish,
        edit: impl FnOnce(&mut GameEntity),
    ) -> Result<()> {
        self.write(|tx| {
            let key = id.to_string();
            if finish.remove_record {
                if tx.execute("DELETE FROM game_records WHERE id = ?1", [&key])? > 0 {
                    game_tombstone_in(tx, &key)?;
                }
            } else {
                let mut game = game_in(tx, "WHERE id = ?1", &key)?
                    .ok_or_else(|| StoreError::not_found("game", id))?;
                edit(&mut game);
                upsert_game_in(tx, &game)?;
                keep_record(tx, &key)?;
                if finish.forget_media {
                    forget_achievement_icons(tx, &key)?;
                }
                if let Some(provider) = &finish.lineage_provider {
                    tx.execute(
                        "DELETE FROM save_lineage WHERE game_id = ?1 AND provider = ?2",
                        params![key, provider],
                    )?;
                }
                release_in(tx, id)?;
            }
            for setting in &finish.settings {
                tx.execute("DELETE FROM settings WHERE key = ?1", [setting.as_str()])?;
            }
            Ok(())
        })
    }
}

/// Refuses a claimed game.
pub(crate) fn not_busy(tx: &Transaction<'_>, id: Uuid) -> Result<()> {
    let claimed = tx
        .query_row(
            "SELECT 1 FROM uninstalls WHERE game_id = ?1",
            [id.to_string()],
            |_| Ok(()),
        )
        .optional()?;
    match claimed {
        Some(()) => Err(StoreError::Busy(id)),
        None => Ok(()),
    }
}

fn release_in(tx: &Transaction<'_>, id: Uuid) -> Result<()> {
    tx.execute(
        "DELETE FROM uninstalls WHERE game_id = ?1",
        [id.to_string()],
    )?;
    Ok(())
}

fn ready_in(tx: &Transaction<'_>, id: Uuid) -> Result<GameEntity> {
    let key = id.to_string();
    let game =
        game_in(tx, "WHERE id = ?1", &key)?.ok_or_else(|| StoreError::not_found("game", id))?;
    not_busy(tx, id)?;
    // A `Broken` game's process may still live, which only its session says.
    let open: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM play_sessions WHERE game_id = ?1 AND ended_at IS NULL)",
        [&key],
        |row| row.get(0),
    )?;
    if game.state.is_running() || open {
        return Err(StoreError::AlreadyRunning(id));
    }
    let jobs: Vec<_> = tx
        .prepare(&format!("{SELECT} WHERE game_id = ?1"))?
        .query_and_then([&key], read_job)?
        .collect::<Result<_>>()?;
    if let Some(job) = jobs.iter().find(|j| j.state.is_active()) {
        return Err(StoreError::TransferActive(job.id));
    }
    if game.state.is_transferring() {
        return Err(StoreError::TransferActive(id));
    }
    if let Some(job) = jobs.iter().find(|j| j.pending_commit.is_some()) {
        return Err(StoreError::HalfApplied(job.id));
    }
    Ok(game)
}

/// A record whose files are gone outlives the jobs that made it.
fn keep_record(tx: &Transaction<'_>, game: &str) -> Result<()> {
    let jobs: Vec<_> = tx
        .prepare(&format!("{SELECT} WHERE game_id = ?1"))?
        .query_and_then([game], read_job)?
        .collect::<Result<_>>()?;
    for mut job in jobs.into_iter().filter(|j| j.record_created) {
        job.record_created = false;
        write_job(tx, &job)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "uninstall_tests.rs"]
mod tests;
