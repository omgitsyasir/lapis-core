//! Swapping a config profile in for a session and back out, without losing either side.

use std::path::{Path, PathBuf};

use lapis_domain::ConfigProfile;
use lapis_fs::copy_atomic;
use uuid::Uuid;

pub use crate::profile_journal::SkippedSession;
use crate::profile_journal::{
    Journal, Phase, SwapFile, backup_path, load, open_sessions, restore_host, save, session_dir,
    session_games,
};
use crate::resolve::Resolver;
use crate::snapshot::is_plain_relative;
use crate::{ResolveContext, Result, SavesError};

/// Copies the profile's files over the live ones, keeping the host's to put back. Files the
/// profile has no copy of yet stay as they are. Returns the other games' journals that
/// could not be read, whose files could therefore not be checked for a clash.
pub fn apply_profile(
    ctx: &ResolveContext,
    data_dir: &Path,
    game_id: Uuid,
    profile: &ConfigProfile,
) -> Result<Vec<SkippedSession>> {
    let session = session_dir(data_dir, game_id);
    if load(&session)?.is_some() {
        return Err(SavesError::SessionActive);
    }
    let mut files = plan(ctx, data_dir, game_id, profile)?;
    let open = open_sessions(data_dir)?;
    for (other, journal) in open.journals {
        for theirs in &journal.files {
            if files.iter().any(|f| fold(&f.live) == fold(&theirs.live)) {
                return Err(SavesError::LiveFileInUse {
                    path: theirs.live.clone(),
                    game_id: other,
                });
            }
        }
    }

    for (index, file) in files.iter_mut().enumerate() {
        file.existed = file.live.is_file();
        if file.existed {
            copy_atomic(&file.live, &backup_path(&session, index))?;
        }
    }
    let mut journal = Journal {
        phase: Phase::Swapping,
        files,
    };
    save(&session, &journal)?;
    let swapped = journal
        .files
        .iter()
        .filter(|f| f.stored.is_file())
        .try_for_each(|f| copy_atomic(&f.stored, &f.live));
    if let Err(error) = swapped {
        restore_host(&session, &journal)?;
        return Err(error.into());
    }
    journal.phase = Phase::Active;
    save(&session, &journal)?;
    Ok(open.skipped)
}

/// Saves the session's edits into the profile and puts the host's files back. Returns
/// whether a profile was applied.
pub fn restore_profile(data_dir: &Path, game_id: Uuid) -> Result<bool> {
    let session = session_dir(data_dir, game_id);
    let Some(mut journal) = load(&session)? else {
        return Ok(false);
    };
    // Only an active session holds the player's edits. While swapping the live files may
    // be half the profile's; once restoring they may be the host's again.
    if journal.phase == Phase::Active {
        for file in journal.files.iter().filter(|f| f.live.is_file()) {
            copy_atomic(&file.live, &file.stored)?;
        }
        journal.phase = Phase::Restoring;
        save(&session, &journal)?;
    }
    restore_host(&session, &journal)?;
    Ok(true)
}

/// The live files a profile is swapped over right now, so that their content isn't taken for
/// the player's own.
pub fn swapped_files(data_dir: &Path, game_id: Uuid) -> Result<Vec<PathBuf>> {
    let journal = load(&session_dir(data_dir, game_id))?;
    let files = journal.into_iter().flat_map(|journal| journal.files);
    Ok(files.map(|file| file.live).collect())
}

/// Restores every session left behind by a crash and returns their games. One that fails
/// doesn't stop the others; they are reported together as [`SavesError::RecoveryFailed`].
/// Games in `keep` are still running: their sessions are left alone and not reported.
pub fn recover_profiles(data_dir: &Path, keep: &[Uuid]) -> Result<Vec<Uuid>> {
    let mut recovered = Vec::new();
    let mut failed = Vec::new();
    let games = session_games(data_dir)?;
    for game_id in games.into_iter().filter(|id| !keep.contains(id)) {
        match restore_profile(data_dir, game_id) {
            Ok(true) => recovered.push(game_id),
            Ok(false) => {}
            Err(error) => failed.push((game_id, error)),
        }
    }
    if failed.is_empty() {
        Ok(recovered)
    } else {
        Err(SavesError::RecoveryFailed { recovered, failed })
    }
}

/// Resolves and validates both ends of every swap.
fn plan(
    ctx: &ResolveContext,
    data_dir: &Path,
    game_id: Uuid,
    profile: &ConfigProfile,
) -> Result<Vec<SwapFile>> {
    let resolver = Resolver::new(ctx)?;
    let store = data_dir.join("config-profiles").join(game_id.to_string());
    let mut files: Vec<SwapFile> = Vec::new();
    for swap in &profile.files {
        let invalid = |path: &str, reason: String| SavesError::InvalidProfilePath {
            path: path.to_owned(),
            reason,
        };
        let live = resolver
            .location(&swap.live_path, None, None)
            .map_err(|reason| invalid(&swap.live_path, format!("{reason:?}")))?
            .path;
        if live.is_dir() {
            return Err(invalid(&swap.live_path, "is a folder".to_owned()));
        }
        let relative = swap.stored_path.replace('\\', "/");
        if relative.is_empty() || !is_plain_relative(&relative) {
            let reason = "must stay inside the profile folder".to_owned();
            return Err(invalid(&swap.stored_path, reason));
        }
        let stored = store.join(relative);
        if files.iter().any(|f| fold(&f.live) == fold(&live)) {
            return Err(SavesError::DuplicateLivePath(live));
        }
        if files.iter().any(|f| fold(&f.stored) == fold(&stored)) {
            return Err(invalid(&swap.stored_path, "used twice".to_owned()));
        }
        files.push(SwapFile {
            live,
            stored,
            existed: false,
        });
    }
    Ok(files)
}

fn fold(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
