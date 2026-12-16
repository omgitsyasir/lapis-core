//! The `game_stats` table: the latest value of each stat a game reports, per platform.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lapis_domain::GameStat;
use rusqlite::{Row, Transaction, params};
use serde_json::Number;
use uuid::Uuid;

use crate::codec::{time_from_text, time_to_text, uuid_from_text};
use crate::{Result, Store, StoreError};

/// The most different stat names kept for one game and platform.
pub const MAX_STAT_NAMES: usize = 10_000;

impl Store {
    /// Keeps the newest value of each stat, all or none. Refused with
    /// [`StoreError::TooManyStats`] when the game would have more than [`MAX_STAT_NAMES`]
    /// different names on the platform, and with `NotFound` for an unknown game.
    pub fn upsert_stats(
        &self,
        game_id: Uuid,
        platform: &str,
        stats: &BTreeMap<String, Number>,
        at: DateTime<Utc>,
    ) -> Result<()> {
        self.write(|tx| {
            game_exists(tx, game_id)?;
            let held = held_names(tx, game_id, platform)?;
            let new = stats.keys().filter(|name| !held.contains(*name)).count();
            if held.len().saturating_add(new) > MAX_STAT_NAMES {
                return Err(StoreError::TooManyStats {
                    game_id,
                    platform: platform.to_owned(),
                });
            }
            let mut upsert = tx.prepare(
                "INSERT INTO game_stats (game_id, platform, name, value, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(game_id, platform, name) DO UPDATE SET
                     value = excluded.value, updated_at = excluded.updated_at",
            )?;
            let (key, at) = (game_id.to_string(), time_to_text(at));
            for (name, value) in stats {
                upsert.execute(params![key, platform, name, value.to_string(), at])?;
            }
            Ok(())
        })
    }

    /// A game's stats by platform, then name.
    pub fn game_stats(&self, game_id: Uuid) -> Result<Vec<GameStat>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM game_stats WHERE game_id = ?1 ORDER BY platform, name")?
                .query_and_then([game_id.to_string()], read_stat)?
                .collect()
        })
    }
}

fn game_exists(tx: &Transaction<'_>, game_id: Uuid) -> Result<()> {
    let found: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM game_records WHERE id = ?1)",
        [game_id.to_string()],
        |row| row.get(0),
    )?;
    match found {
        true => Ok(()),
        false => Err(StoreError::not_found("game", game_id)),
    }
}

fn held_names(
    tx: &Transaction<'_>,
    game_id: Uuid,
    platform: &str,
) -> Result<std::collections::HashSet<String>> {
    tx.prepare("SELECT name FROM game_stats WHERE game_id = ?1 AND platform = ?2")?
        .query_map(params![game_id.to_string(), platform], |row| row.get(0))?
        .map(|name| name.map_err(StoreError::from))
        .collect()
}

fn read_stat(row: &Row<'_>) -> Result<GameStat> {
    let value: String = row.get("value")?;
    let number = serde_json::from_str::<Number>(&value);
    Ok(GameStat {
        game_id: uuid_from_text("game_stats.game_id", &row.get::<_, String>("game_id")?)?,
        platform: row.get("platform")?,
        name: row.get("name")?,
        value: number.map_err(|_| StoreError::corrupt("game_stats.value", value))?,
        updated_at: time_from_text(
            "game_stats.updated_at",
            &row.get::<_, String>("updated_at")?,
        )?,
    })
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
