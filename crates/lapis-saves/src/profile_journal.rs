//! What a config swap has done so far, under `{data_dir}/config-sessions/{game_id}/`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lapis_fs::{copy_atomic, remove_file_if_exists, write_atomic};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{at, bad_json};
use crate::{Result, SavesError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Phase {
    /// Profile files are going in; the live files are not the player's yet.
    Swapping,
    Active,
    /// The session's edits are saved; only the host files remain to be put back.
    Restoring,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SwapFile {
    pub live: PathBuf,
    pub stored: PathBuf,
    pub existed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Journal {
    pub phase: Phase,
    pub files: Vec<SwapFile>,
}

pub(crate) fn sessions_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("config-sessions")
}

pub(crate) fn session_dir(data_dir: &Path, game_id: Uuid) -> PathBuf {
    sessions_dir(data_dir).join(game_id.to_string())
}

fn journal_path(session: &Path) -> PathBuf {
    session.join("journal.json")
}

/// The host's copy of the live file at `index`.
pub(crate) fn backup_path(session: &Path, index: usize) -> PathBuf {
    session.join("backup").join(index.to_string())
}

pub(crate) fn load(session: &Path) -> Result<Option<Journal>> {
    let path = journal_path(session);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(bad_json(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(at(path)(e)),
    }
}

pub(crate) fn save(session: &Path, journal: &Journal) -> Result<()> {
    let path = journal_path(session);
    let json = serde_json::to_vec_pretty(journal).map_err(bad_json(&path))?;
    Ok(write_atomic(&path, &json)?)
}

/// A config session whose journal can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedSession {
    pub game_id: Uuid,
    pub reason: String,
}

/// The journals that could be read, and the games whose journal doesn't parse.
#[derive(Debug, Default)]
pub(crate) struct OpenSessions {
    pub journals: Vec<(Uuid, Journal)>,
    pub skipped: Vec<SkippedSession>,
}

pub(crate) fn open_sessions(data_dir: &Path) -> Result<OpenSessions> {
    let mut open = OpenSessions::default();
    for game_id in session_games(data_dir)? {
        match load(&session_dir(data_dir, game_id)) {
            Ok(Some(journal)) => open.journals.push((game_id, journal)),
            Ok(None) => {}
            Err(error @ SavesError::Json { .. }) => open.skipped.push(SkippedSession {
                game_id,
                reason: error.to_string(),
            }),
            Err(error) => return Err(error),
        }
    }
    Ok(open)
}

/// Every game that has a session folder, with or without a journal, in order.
pub(crate) fn session_games(data_dir: &Path) -> Result<Vec<Uuid>> {
    let folder = sessions_dir(data_dir);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(at(folder)(e)),
    };
    let mut games = Vec::new();
    for entry in entries {
        let name = entry.map_err(at(&folder))?.file_name();
        games.extend(name.to_str().and_then(|n| Uuid::parse_str(n).ok()));
    }
    games.sort_unstable();
    Ok(games)
}

/// Puts the host's files back and closes the session. Safe to repeat.
pub(crate) fn restore_host(session: &Path, journal: &Journal) -> Result<()> {
    for (index, file) in journal.files.iter().enumerate() {
        if file.existed {
            let backup = backup_path(session, index);
            if !backup.is_file() {
                return Err(SavesError::CorruptBlob(backup));
            }
            copy_atomic(&backup, &file.live)?;
        } else {
            remove_file_if_exists(&file.live)?;
        }
    }
    // The journal goes first: backups without one are only leftovers.
    remove_file_if_exists(&journal_path(session))?;
    match fs::remove_dir_all(session) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(at(session)(e)),
        _ => Ok(()),
    }
}
