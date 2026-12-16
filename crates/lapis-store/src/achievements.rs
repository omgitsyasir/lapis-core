//! Achievement definitions, and each device's progress with them. The two are kept apart:
//! an unlock may arrive before its definition, and replacing the definitions loses none.

use std::collections::HashMap;

use lapis_domain::{Achievement, AchievementDefinition, AchievementProgress};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

use crate::alias_view::{AliasView, shown_in};
use crate::codec::{opt_time_from_text, time_to_text};
use crate::op_emit::{achievement_op_in, definitions_op_in, synced_definitions};
use crate::uninstall::not_busy;
use crate::{Result, Store, StoreError};

const PROGRESS: &str =
    "SELECT api_name, device, unlocked_at, \"current\", \"max\" FROM achievement_unlocks";

/// What [`Store::record_achievement`] found and wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    /// Of all devices together.
    pub progress: AchievementProgress,
    /// No device had unlocked it until this report.
    pub first_unlock: bool,
}

impl Store {
    /// Replaces the game's definitions, keeping the given order. Unlocks stay as they are.
    pub fn set_achievements(
        &self,
        game_id: Uuid,
        definitions: &[AchievementDefinition],
    ) -> Result<()> {
        self.write(|tx| {
            let key = game_id.to_string();
            exists(tx, game_id)?;
            not_busy(tx, game_id)?;
            let before = synced_definitions(&definitions_in(tx, &key)?)?;
            let after = synced_definitions(definitions)?;
            replace_definitions_in(tx, &key, definitions)?;
            if before != after {
                definitions_op_in(tx, &key, &after)?;
            }
            Ok(())
        })
    }

    /// The defined achievements in their order, each with every device's progress merged.
    pub fn achievements(&self, game_id: Uuid) -> Result<Vec<Achievement>> {
        self.read(|tx| {
            exists(tx, game_id)?;
            // Aliased records are one game: their unlocks union, and the definitions come
            // from the record shown, else the first member that has any.
            let view = AliasView::load(tx)?;
            let mut members = view.group(game_id);
            let shown = shown_in(tx, &view, game_id)?;
            members.sort_by_key(|member| *member != shown);
            let list = serde_json::json!(members).to_string();
            let mut progress: HashMap<String, AchievementProgress> = HashMap::new();
            let mut statement = tx.prepare(&format!(
                "{PROGRESS} WHERE game_id IN (SELECT value FROM json_each(?1))"
            ))?;
            for row in statement.query_and_then([&list], read_progress)? {
                let (api_name, _, one) = row?;
                progress.entry(api_name).or_default().merge(&one);
            }
            let mut definitions = Vec::new();
            for member in &members {
                definitions = definitions_in(tx, &member.to_string())?;
                if !definitions.is_empty() {
                    break;
                }
            }
            Ok(definitions
                .into_iter()
                .map(|definition| Achievement {
                    rarity: definition.rarity(),
                    progress: progress
                        .get(&definition.api_name)
                        .copied()
                        .unwrap_or_default(),
                    definition,
                })
                .collect())
        })
    }

    /// One definition by the name the game uses; `None` for an unknown game or name.
    pub fn achievement_definition(
        &self,
        game_id: Uuid,
        api_name: &str,
    ) -> Result<Option<AchievementDefinition>> {
        self.read(|tx| {
            let document: Option<String> = tx
                .query_row(
                    "SELECT document FROM achievements WHERE game_id = ?1 AND api_name = ?2",
                    params![game_id.to_string(), api_name],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(document
                .map(|document| serde_json::from_str(&document))
                .transpose()?)
        })
    }

    /// Merges a report into this device's progress. Needs no definition of `api_name`.
    pub fn record_achievement(
        &self,
        game_id: Uuid,
        api_name: &str,
        device: &str,
        report: &AchievementProgress,
    ) -> Result<Recorded> {
        self.write(|tx| {
            exists(tx, game_id)?;
            let key = game_id.to_string();
            let mut mine = *report;
            let mut others = AchievementProgress::default();
            let mut statement =
                tx.prepare(&format!("{PROGRESS} WHERE game_id = ?1 AND api_name = ?2"))?;
            let mut was_unlocked = false;
            let mut before = None;
            for row in statement.query_and_then([&key, api_name], read_progress)? {
                let (_, from, one) = row?;
                was_unlocked |= one.unlocked_at.is_some();
                if from == device {
                    before = Some(one);
                    mine.merge(&one);
                } else {
                    others.merge(&one);
                }
            }
            write_progress_in(tx, &key, api_name, device, &mine)?;
            if before != Some(mine) {
                achievement_op_in(tx, &key, api_name, device, &mine)?;
            }
            let mut progress = others;
            progress.merge(&mine);
            Ok(Recorded {
                progress,
                first_unlock: !was_unlocked && report.unlocked_at.is_some(),
            })
        })
    }
}

/// Replaces the game's definitions without appending an op.
pub(crate) fn replace_definitions_in(
    tx: &Transaction<'_>,
    game: &str,
    definitions: &[AchievementDefinition],
) -> Result<()> {
    tx.execute("DELETE FROM achievements WHERE game_id = ?1", [game])?;
    let mut insert = tx.prepare(
        "INSERT INTO achievements (game_id, api_name, position, document)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (position, definition) in (0_i64..).zip(definitions) {
        let document = serde_json::to_string(definition)?;
        insert.execute(params![game, definition.api_name, position, document])?;
    }
    Ok(())
}

/// Sets one device's progress row, without an op.
fn write_progress_in(
    tx: &Transaction<'_>,
    game: &str,
    api_name: &str,
    device: &str,
    progress: &AchievementProgress,
) -> Result<()> {
    tx.execute(
        "INSERT INTO achievement_unlocks
             (game_id, api_name, device, unlocked_at, \"current\", \"max\")
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(game_id, api_name, device) DO UPDATE SET
             unlocked_at = excluded.unlocked_at,
             \"current\" = excluded.\"current\",
             \"max\" = excluded.\"max\"",
        params![
            game,
            api_name,
            device,
            progress.unlocked_at.map(time_to_text),
            progress.current,
            progress.max
        ],
    )?;
    Ok(())
}

/// Merges a received report into one device's row without an op. True when the row changed.
pub(crate) fn merge_progress_in(
    tx: &Transaction<'_>,
    game: &str,
    api_name: &str,
    device: &str,
    report: &AchievementProgress,
) -> Result<bool> {
    let mut merged = *report;
    let mut before = None;
    let mut statement = tx.prepare(&format!(
        "{PROGRESS} WHERE game_id = ?1 AND api_name = ?2 AND device = ?3"
    ))?;
    for row in statement.query_and_then([game, api_name, device], read_progress)? {
        let (_, _, one) = row?;
        before = Some(one);
        merged.merge(&one);
    }
    if before == Some(merged) {
        return Ok(false);
    }
    write_progress_in(tx, game, api_name, device, &merged)?;
    Ok(true)
}

/// Every row of one device's progress: game id, api name and what it reported.
pub(crate) fn progress_of_device(
    tx: &Transaction<'_>,
    device: &str,
) -> Result<Vec<(String, String, AchievementProgress)>> {
    tx.prepare(
        "SELECT game_id, api_name, unlocked_at, \"current\", \"max\" FROM achievement_unlocks
         WHERE device = ?1 ORDER BY game_id, api_name",
    )?
    .query_and_then([device], |row| {
        let progress = AchievementProgress {
            unlocked_at: opt_time_from_text("achievement_unlocks.unlocked_at", row.get(2)?)?,
            current: row.get(3)?,
            max: row.get(4)?,
        };
        Ok((row.get(0)?, row.get(1)?, progress))
    })?
    .collect()
}

/// Rewrites the game's definitions without their cached icons.
pub(crate) fn forget_achievement_icons(tx: &Transaction<'_>, game: &str) -> Result<()> {
    let mut update =
        tx.prepare("UPDATE achievements SET document = ?3 WHERE game_id = ?1 AND api_name = ?2")?;
    for mut definition in definitions_in(tx, game)? {
        definition.forget_local_icons();
        let document = serde_json::to_string(&definition)?;
        update.execute(params![game, definition.api_name, document])?;
    }
    Ok(())
}

pub(crate) fn definitions_in(
    tx: &Transaction<'_>,
    game: &str,
) -> Result<Vec<AchievementDefinition>> {
    tx.prepare("SELECT document FROM achievements WHERE game_id = ?1 ORDER BY position")?
        .query_and_then([game], |row| {
            Ok(serde_json::from_str(&row.get::<_, String>(0)?)?)
        })?
        .collect()
}

fn exists(tx: &Transaction<'_>, game_id: Uuid) -> Result<()> {
    let found: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM game_records WHERE id = ?1)",
        [game_id.to_string()],
        |row| row.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(StoreError::not_found("game", game_id))
    }
}

/// The api name, the device and what it reported.
fn read_progress(row: &Row<'_>) -> Result<(String, String, AchievementProgress)> {
    let progress = AchievementProgress {
        unlocked_at: opt_time_from_text("achievement_unlocks.unlocked_at", row.get(2)?)?,
        current: row.get(3)?,
        max: row.get(4)?,
    };
    Ok((row.get(0)?, row.get(1)?, progress))
}

#[cfg(test)]
#[path = "achievements_tests.rs"]
mod tests;
