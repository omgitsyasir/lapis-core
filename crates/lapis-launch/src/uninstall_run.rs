//! Deleting what was journaled, recording it, and doing the same for what an engine that
//! stopped left.

use std::fs;
use std::io;
use std::path::Path;

use lapis_domain::{
    ArtworkImage, GameEntity, GameSourceKind, GameState, InstallOrigin, KeptItem, KeptReason,
    OverlayState, STORE_IDENTITY_PREFIX, SettingName, UninstallCategory, UninstallItem,
    UninstallOptions, cache_paths_key, overlay_bindings_key,
};
use lapis_fs::{hash_file, remove_file_if_exists};
use lapis_saves::LOCAL_PROVIDER;
use lapis_store::UninstallFinish;
use uuid::Uuid;

use crate::overlays::marker_key;
use crate::postexit::run_record_key;
use crate::run_attributes::run_attributes_key;
use crate::suspend::journal_key;
use crate::uninstall::{Doomed, Journal, Phase};
use crate::uninstall_guard::{Disk, Spot, refuse, unsafe_path};
use crate::uninstall_plan::data_folder;
use crate::{RecoveryReport, Result};

#[derive(Debug, Default)]
pub(crate) struct Done {
    pub removed: Vec<UninstallItem>,
    /// Save files written since they were listed.
    pub changed: Vec<KeptItem>,
}

/// Deletes the items and records the uninstall. A failure releases the game, `Broken` if its
/// install folder is partly or wholly gone, so that a retry can plan afresh.
pub(crate) fn carry_out(
    disk: &Disk<'_>,
    game_id: Uuid,
    options: &UninstallOptions,
    items: &[Doomed],
) -> Result<Done> {
    let done = delete(items).and_then(|done| match finish(disk, game_id, options) {
        Ok(()) => Ok(done),
        Err(error) => Err(error.to_string()),
    });
    done.map_err(|message| {
        let detail = format!("uninstall incomplete: {message}");
        // The install folder goes first, so whatever failed, its removal had begun.
        let broken = removes_files(items).then_some(detail.as_str());
        // Should this fail too, the journal is taken up on the next start.
        let _ = disk.store.fail_uninstall(game_id, broken);
        refuse("uninstall.incomplete", detail.clone())
    })
}

fn removes_files(items: &[Doomed]) -> bool {
    items
        .iter()
        .any(|d| d.item.category == UninstallCategory::Files)
}

fn delete(items: &[Doomed]) -> std::result::Result<Done, String> {
    let mut done = Done::default();
    for Doomed { item, blake3 } in items {
        let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", item.path.display());
        let meta = match fs::symlink_metadata(&item.path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                done.removed.push(item.clone());
                continue;
            }
            Err(e) => return Err(failed(&e)),
        };
        if item.folder {
            if meta.is_symlink() || !meta.is_dir() {
                return Err(failed(&"it is no longer a folder"));
            }
            remove_tree(&item.path).map_err(|e| failed(&e))?;
        } else {
            if let Some(hash) = blake3 {
                let same =
                    meta.is_file() && hash_file(&item.path).map_err(|e| failed(&e))?.1 == *hash;
                if !same {
                    done.changed.push(KeptItem {
                        category: item.category,
                        path: item.path.to_string_lossy().into_owned(),
                        reason: KeptReason::Changed,
                    });
                    continue;
                }
            }
            if remove_file_if_exists(&item.path).is_err() {
                make_writable(&item.path);
                remove_file_if_exists(&item.path).map_err(|e| failed(&e))?;
            }
        }
        done.removed.push(item.clone());
    }
    Ok(done)
}

/// Removes a tree without following links, clearing read-only marks if that is refused.
fn remove_tree(path: &Path) -> io::Result<()> {
    if fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }
    make_writable(path);
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Clears the read-only attribute, which stops a deletion on Windows. Best effort: the
/// deletion that follows says what is still in the way.
#[cfg(windows)]
fn make_writable(path: &Path) {
    let mut pending = vec![path.to_path_buf()];
    while let Some(path) = pending.pop() {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        let mut permissions = meta.permissions();
        if permissions.readonly() {
            // On Windows this is only the attribute.
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = fs::set_permissions(&path, permissions);
        }
        if meta.is_dir() {
            let entries = fs::read_dir(&path).into_iter().flatten().flatten();
            pending.extend(entries.map(|entry| entry.path()));
        }
    }
}

#[cfg(not(windows))]
fn make_writable(_: &Path) {}

fn finish(disk: &Disk<'_>, game_id: Uuid, options: &UninstallOptions) -> Result<()> {
    let mut settings: Vec<SettingName> = Vec::new();
    if options.files || options.remove_record {
        settings.push(marker_key(game_id).into_name());
        settings.push(overlay_bindings_key(game_id).into_name());
    }
    if options.remove_record {
        settings.push(cache_paths_key(game_id).into_name());
        settings.push(run_record_key(game_id).into_name());
        settings.push(run_attributes_key(game_id).into_name());
        settings.push(journal_key(game_id).into_name());
        // What the game reported about the player.
        let reported = format!("@{game_id}");
        let identities = disk.store.setting_keys(&STORE_IDENTITY_PREFIX, "")?;
        settings.extend(
            identities
                .into_iter()
                .filter(|k| k.suffix().ends_with(&reported)),
        );
    }
    let finish = UninstallFinish {
        remove_record: options.remove_record,
        lineage_provider: options.snapshots.then(|| LOCAL_PROVIDER.to_owned()),
        settings,
        forget_media: options.media,
    };
    disk.store
        .finish_uninstall(game_id, &finish, |game| apply_changes(game, options))?;
    Ok(())
}

/// What a kept record says once `options` has been carried out.
pub(crate) fn apply_changes(game: &mut GameEntity, options: &UninstallOptions) {
    if options.files && game.is_installed_here() {
        let folder = game.install_dir.take().map(|dir| Spot::of(&dir));
        game.install_size_bytes = None;
        game.tree_hash = None;
        game.version = None;
        game.install_origin = InstallOrigin::default();
        game.overlay = OverlayState::default();
        for dlc in &mut game.dlc {
            dlc.installed = false;
        }
        game.sources.retain(|source| {
            source.kind != GameSourceKind::Local
                || Some(Spot::of(Path::new(&source.external_key))) != folder
        });
        let offered = game.sources.iter().any(|s| {
            matches!(
                s.kind,
                GameSourceKind::Server | GameSourceKind::Depot | GameSourceKind::Peer
            )
        });
        let to = if offered {
            GameState::Available
        } else {
            GameState::Catalog
        };
        // Every state a game can be uninstalled from may move to either.
        let _ = game.transition_to(to);
        game.state_detail = None;
    }
    if options.config_profiles {
        game.config_profiles.clear();
    }
    if options.media {
        game.artwork.images.retain_mut(forget_local);
        for dlc in &mut game.dlc {
            if let Some(header) = &mut dlc.header
                && !forget_local(header)
            {
                dlc.header = None;
            }
        }
    }
}

/// Drops the cached paths; false when the image is then nowhere.
fn forget_local(image: &mut ArtworkImage) -> bool {
    image.local_path = None;
    image.thumb_path = None;
    image.remote_url.is_some() || image.thumb_url.is_some() || image.stream_url.is_some()
}

/// Releases the uninstalls that had deleted nothing and finishes the others. One game's
/// failure doesn't stop the rest.
pub(crate) fn recover(disk: &Disk<'_>, report: &mut RecoveryReport) {
    let journals = match disk.store.uninstalls::<serde_json::Value>() {
        Ok(journals) => journals,
        Err(error) => return report.fail(None, error),
    };
    for (game_id, value) in journals {
        match serde_json::from_value::<Journal>(value) {
            Err(error) => {
                let _ = disk.store.fail_uninstall(game_id, None);
                report.fail(Some(game_id), format!("uninstall: {error}"));
            }
            Ok(journal) if journal.phase == Phase::Preparing => {
                match disk.store.release_uninstall(game_id) {
                    Ok(()) => report.cancelled_uninstalls.push(game_id),
                    Err(error) => report.fail(Some(game_id), error),
                }
            }
            Ok(journal) => match resume(disk, game_id, &journal) {
                Ok(()) => report.finished_uninstalls.push(game_id),
                Err(error) => report.fail(Some(game_id), error),
            },
        }
    }
}

fn resume(disk: &Disk<'_>, game_id: Uuid, journal: &Journal) -> Result<()> {
    if let Err(error) = guard_again(disk, game_id, journal) {
        let detail = format!("uninstall incomplete: {error}");
        let broken = removes_files(&journal.items).then_some(detail.as_str());
        disk.store.fail_uninstall(game_id, broken)?;
        return Err(error);
    }
    carry_out(disk, game_id, &journal.options, &journal.items)?;
    Ok(())
}

/// The folders may have changed since they were checked.
fn guard_again(disk: &Disk<'_>, game_id: Uuid, journal: &Journal) -> Result<()> {
    let Some(game) = disk.store.game(game_id)? else {
        return Ok(());
    };
    for Doomed { item, .. } in &journal.items {
        match data_folder(disk.data_dir, &game, item.category) {
            Some(folder) if folder != item.path => {
                return Err(unsafe_path(&item.path, "it is not the game's folder"));
            }
            Some(_) => {}
            None => disk.check(game_id, journal.options.prefix.as_ref(), &item.path)?,
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "uninstall_recovery_tests.rs"]
mod tests;
