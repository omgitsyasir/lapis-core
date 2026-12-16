//! Applying received config profiles (`protocol/v1/lapis-sync.md` §3.5). The newest op per
//! profile decides. A file travels as a blob reference and is stored here as
//! `sync/<profileId>/<blob>`; the file itself is written from the blob store later.

use lapis_domain::{ConfigFileSwap, ConfigProfile, ConfigTarget, OpKind, is_blob_hex};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Deserialize;
use uuid::Uuid;

use crate::codec::{enum_from_text, uuid_from_text};
use crate::merge_datasets::Outcome;
use crate::merge_game::is_stored;
use crate::merge_lww::{Candidate, candidates_in, winner};
use crate::merge_report::MergeReport;
use crate::{Result, StoreError};

/// The value of a `configProfile` op.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfileValue {
    pub game_id: Uuid,
    pub name: String,
    pub target: ConfigTarget,
    #[serde(default)]
    pub files: Vec<ProfileFile>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfileFile {
    pub live_path: String,
    #[serde(default)]
    pub blob: Option<String>,
}

impl ProfileValue {
    pub(crate) fn check(&self) -> Result<(), String> {
        for file in &self.files {
            if file.live_path.is_empty() {
                return Err("a profile file has no livePath".to_owned());
            }
            if file.blob.as_deref().is_some_and(|blob| !is_blob_hex(blob)) {
                return Err("a profile file's blob is not a blob name".to_owned());
            }
        }
        Ok(())
    }
}

/// The games whose record lists the profile, with their profiles.
fn holders_in(tx: &Transaction<'_>, id: Uuid) -> Result<Vec<(Uuid, Vec<ConfigProfile>)>> {
    let mut statement = tx.prepare(
        "SELECT id, json_extract(document, '$.configProfiles') FROM game_records
         WHERE EXISTS (SELECT 1 FROM json_each(game_records.document, '$.configProfiles')
                       WHERE json_extract(value, '$.id') = ?1)",
    )?;
    let rows = statement.query_map([id.to_string()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (game, profiles) = row?;
        let game = uuid_from_text("game_records.id", &game)?;
        found.push((game, serde_json::from_str(&profiles)?));
    }
    Ok(found)
}

fn profiles_of(tx: &Transaction<'_>, game: Uuid) -> Result<Vec<ConfigProfile>> {
    let text: Option<Option<String>> = tx
        .query_row(
            "SELECT json_extract(document, '$.configProfiles') FROM game_records WHERE id = ?1",
            [game.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    match text.flatten() {
        Some(text) => Ok(serde_json::from_str(&text)?),
        None => Ok(Vec::new()),
    }
}

fn write_profiles(tx: &Transaction<'_>, game: Uuid, profiles: &[ConfigProfile]) -> Result<()> {
    tx.execute(
        "UPDATE game_records SET document = json_set(document, '$.configProfiles', json(?2))
         WHERE id = ?1",
        params![game.to_string(), serde_json::to_string(profiles)?],
    )?;
    Ok(())
}

fn is_running(tx: &Transaction<'_>, game: Uuid) -> Result<bool> {
    let state: Option<String> = tx
        .query_row(
            "SELECT state FROM device_installs WHERE game_id = ?1",
            [game.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match state {
        Some(state) => {
            enum_from_text::<lapis_domain::GameState>("device_installs.state", &state)?.is_running()
        }
        None => false,
    })
}

/// The files of the received profile as stored here. A file that carries no blob keeps what
/// this record has for that path, else what the newest earlier op carried for it; a file with
/// neither is left out until an op brings its blob.
fn files_of(
    id: Uuid,
    received: &ProfileValue,
    local: Option<&ConfigProfile>,
    earlier: &[&Candidate],
) -> Result<Vec<ConfigFileSwap>> {
    let mut files = Vec::new();
    for file in &received.files {
        let stored = |blob: &str| ConfigFileSwap {
            live_path: file.live_path.clone(),
            stored_path: format!("sync/{id}/{blob}"),
        };
        if let Some(blob) = &file.blob {
            files.push(stored(blob));
        } else if let Some(have) =
            local.and_then(|p| p.files.iter().find(|f| f.live_path == file.live_path))
        {
            files.push(have.clone());
        } else {
            for candidate in earlier {
                let Some(value) = candidate.value() else {
                    continue;
                };
                let before: ProfileValue = serde_json::from_value(value.clone())?;
                let carried = before
                    .files
                    .iter()
                    .find(|f| f.live_path == file.live_path)
                    .and_then(|f| f.blob.as_deref());
                if let Some(blob) = carried {
                    files.push(stored(blob));
                    break;
                }
            }
        }
    }
    Ok(files)
}

/// Makes the record lists agree with the newest op of the profile `entity`.
pub(crate) fn apply_profile(
    tx: &Transaction<'_>,
    entity: &str,
    report: &mut MergeReport,
) -> Result<Outcome> {
    let id = Uuid::parse_str(entity).map_err(|_| StoreError::corrupt("sync_ops.entity", entity))?;
    let candidates = candidates_in(tx, OpKind::ConfigProfile, entity)?;
    let Some(newest) = winner(&candidates) else {
        return Ok(Outcome::Done { changed: false });
    };
    let holders = holders_in(tx, id)?;
    let received: Option<ProfileValue> = match newest.value() {
        Some(value) => Some(serde_json::from_value(value.clone())?),
        None => None,
    };

    // A profile may be swapped in right now: it is updated once the game has exited.
    let mut touched: Vec<Uuid> = holders.iter().map(|(game, _)| *game).collect();
    if let Some(received) = &received {
        if !is_stored(tx, &received.game_id.to_string())? {
            return Ok(Outcome::Waiting);
        }
        touched.push(received.game_id);
    }
    for game in &touched {
        if is_running(tx, *game)? {
            return Ok(Outcome::Waiting);
        }
    }

    let mut changed = false;
    let target = received.as_ref().map(|r| r.game_id);
    for (game, profiles) in &holders {
        if Some(*game) == target {
            continue;
        }
        let kept: Vec<ConfigProfile> = profiles.iter().filter(|p| p.id != id).cloned().collect();
        write_profiles(tx, *game, &kept)?;
        report.profiles_changed.insert(*game);
        report.changed_games.insert(*game);
        changed = true;
    }
    if let Some(received) = received {
        let mut profiles = profiles_of(tx, received.game_id)?;
        let at = profiles.iter().position(|p| p.id == id);
        let mut earlier: Vec<&Candidate> = candidates
            .iter()
            .filter(|c| c.order != newest.order)
            .collect();
        earlier.sort_by(|a, b| b.order.cmp(&a.order));
        let files = files_of(id, &received, at.map(|at| &profiles[at]), &earlier)?;
        let profile = ConfigProfile {
            id,
            name: received.name.clone(),
            target: received.target.clone(),
            files,
        };
        match at {
            Some(at) if profiles[at] == profile => {}
            Some(at) => {
                profiles[at] = profile;
                write_profiles(tx, received.game_id, &profiles)?;
                report.profiles_changed.insert(received.game_id);
                changed = true;
            }
            None => {
                profiles.push(profile);
                write_profiles(tx, received.game_id, &profiles)?;
                report.profiles_changed.insert(received.game_id);
                changed = true;
            }
        }
        if changed {
            report.changed_games.insert(received.game_id);
        }
    }
    Ok(Outcome::Done { changed })
}
