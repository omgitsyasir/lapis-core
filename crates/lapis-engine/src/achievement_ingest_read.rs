//! Reading achievement files and merging their unlocks: blocking work for the ingest watcher
//! and for dry runs.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use lapis_domain::{DiagnosticLevel, DiagnosticSource, GameEntity, Runtime};
use lapis_saves::achievements::MAX_SOURCE_BYTES;
use lapis_saves::{
    AchievementFileParser, FileUnlock, ParseError, ResolveContext, StoreUsers, match_source_files,
};
use uuid::Uuid;

use crate::AchievementReport;
use crate::achievement_rules::source_label;
use crate::achievements::unlock;
use crate::diagnostics::entry;
use crate::engine::Inner;

pub(crate) const UNREADABLE: &str = "achievements.sourceUnreadable";

/// A file's unlocks, or why it can't be read.
pub(crate) fn read_file(
    path: &Path,
    parser: &dyn AchievementFileParser,
) -> Result<Vec<FileUnlock>, String> {
    let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
    if metadata.len() > MAX_SOURCE_BYTES as u64 {
        return Err(ParseError::TooLarge.to_string());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    parser.parse(&bytes).map_err(|e| e.to_string())
}

/// What `{InstallDir}` and the variables mean for a game without a run of this engine.
pub(crate) fn native_context(inner: &Inner, game: &GameEntity) -> ResolveContext {
    // Without an install here, `{InstallDir}` points at a folder that is never made.
    let install_dir = game
        .install_dir
        .clone()
        .filter(|_| game.is_installed_here())
        .unwrap_or_else(|| inner.data_dir.join("no-install").join(game.id.to_string()));
    ResolveContext {
        env: inner.host.clone(),
        runtime: Runtime::Native,
        install_dir,
        prefix: None,
        users: StoreUsers::default(),
    }
}

/// What one run's watcher remembers between reads; dropped when the run ends.
#[derive(Debug, Default)]
pub(crate) struct RunState {
    /// Each file's modification time and size when last read.
    pub seen: HashMap<PathBuf, (Option<SystemTime>, u64)>,
    /// Files already reported unreadable in this run.
    pub reported: HashSet<PathBuf>,
}

/// Reads the game's sources and merges what they unlock. With `all`, every file is read
/// whether or not it changed. Blocking; never fails: what can't be read is a diagnostic.
pub(crate) fn ingest(
    inner: &Inner,
    game_id: Uuid,
    context: &ResolveContext,
    state: &mut RunState,
    all: bool,
) {
    // One that can't be read now is read on the next tick.
    let Ok(Some(game)) = inner.store.game(game_id) else {
        return;
    };
    for rule in &game.achievement_sources {
        let Some(parser) = lapis_saves::achievement_parser(&rule.format) else {
            continue;
        };
        // A variable this device can't resolve is not the file's fault.
        let Ok(files) = match_source_files(context, &rule.path) else {
            continue;
        };
        for path in files {
            let stamp = fs::metadata(&path).map(|m| (m.modified().ok(), m.len()));
            let Ok(stamp) = stamp else {
                continue;
            };
            if !all && state.seen.get(&path) == Some(&stamp) {
                continue;
            }
            state.seen.insert(path.clone(), stamp);
            match read_file(&path, parser) {
                Ok(unlocks) => merge(inner, game_id, parser.id(), unlocks, stamp.0),
                Err(reason) => report(inner, game_id, state, path, &reason),
            }
        }
    }
}

fn merge(
    inner: &Inner,
    game_id: Uuid,
    format: &str,
    unlocks: Vec<FileUnlock>,
    modified: Option<SystemTime>,
) {
    let now = Utc::now();
    let modified = modified.map(DateTime::<Utc>::from).map(|t| t.min(now));
    for found in unlocks.into_iter().filter(|u| u.unlocked) {
        let report = AchievementReport {
            api_name: found.api_name,
            unlocked_at: found.unlocked_at.map(|t| t.min(now)).or(modified),
            current: None,
            max: None,
            source: Some(source_label(format)),
        };
        // A refused entry is skipped; the rest still count.
        let _ = unlock(inner, game_id, report);
    }
}

fn report(inner: &Inner, game_id: Uuid, state: &mut RunState, path: PathBuf, reason: &str) {
    let message = format!("{}: {reason}", path.display());
    if state.reported.insert(path) {
        let level = DiagnosticLevel::Warning;
        let found = entry(
            level,
            DiagnosticSource::Launch,
            UNREADABLE,
            message,
            Some(game_id),
        );
        inner.log.write(vec![found]);
    }
}
