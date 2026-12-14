//! Asking a metadata provider about a game and writing what it says into the library.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, absolute};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::Utc;
use lapis_domain::{Achievement, CanonicalId, GameEntity};
use lapis_extensions::DescribeRequest;
use lapis_store::StoreError;
use lapis_transfers::CancelSignal;
use tokio::sync::watch;
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library_error::{game_not_found, provider_failure};
use crate::refresh_check::{Proposal, Staging, check};
use crate::{LapisEngine, RefreshOptions, RefreshResult, Result};
use crate::{achievements, dlc, media, refresh_media, refresh_merge as merge};

/// Under the data folder; holds a folder per running refresh.
pub(crate) const STAGING_FOLDER: &str = "metadata-staging";
const LANGUAGE: &str = "en";

impl LapisEngine {
    /// Asks the metadata provider for the game's namespace to describe it, and writes the
    /// answer: by default only into gaps, with `replace` over what is there. Launch actions and
    /// save paths are written only for a game installed here. All of the answer is checked
    /// first, so one bad part writes nothing.
    pub async fn refresh_metadata(
        &self,
        id: Uuid,
        options: RefreshOptions,
    ) -> Result<RefreshResult> {
        self.run(move |inner| refresh(inner, id, options)).await
    }

    /// Stops a running refresh of the game, which then ends with `metadata.cancelled` and
    /// writes nothing. `false` if there was none to stop.
    pub async fn cancel_metadata_refresh(&self, id: Uuid) -> Result<bool> {
        self.run(move |inner| async move { Ok(inner.refreshes.cancel(id)) })
            .await
    }
}

/// The refreshes now running, one for a game at most.
#[derive(Debug, Default)]
pub(crate) struct Refreshes(Mutex<Running>);

#[derive(Debug, Default)]
struct Running {
    /// Set by shutdown: whatever starts from now on is cancelled.
    closed: bool,
    games: HashMap<Uuid, Refresh>,
}

#[derive(Debug)]
struct Refresh {
    cancel: watch::Sender<bool>,
    /// Too late to cancel.
    writing: bool,
}

impl Refreshes {
    fn lock(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a refresh of `id` is registered.
    pub(crate) fn is_busy(&self, id: Uuid) -> bool {
        self.lock().games.contains_key(&id)
    }

    fn begin(&self, id: Uuid) -> Result<CancelSignal, LibraryError> {
        let mut running = self.lock();
        if running.games.contains_key(&id) {
            return Err(LibraryError::MetadataBusy(id));
        }
        let (cancel, signal) = CancelSignal::new();
        cancel.send_replace(running.closed);
        let refresh = Refresh {
            cancel,
            writing: false,
        };
        running.games.insert(id, refresh);
        Ok(signal)
    }

    fn cancel(&self, id: Uuid) -> bool {
        match self.lock().games.get(&id) {
            Some(refresh) if !refresh.writing => {
                refresh.cancel.send_replace(true);
                true
            }
            _ => false,
        }
    }

    /// The point of no return: `false` if the refresh has been cancelled.
    fn start_writing(&self, id: Uuid) -> bool {
        let mut running = self.lock();
        let Some(refresh) = running.games.get_mut(&id) else {
            return false;
        };
        refresh.writing = !*refresh.cancel.borrow();
        refresh.writing
    }

    pub(crate) fn close(&self) {
        let mut running = self.lock();
        running.closed = true;
        for refresh in running.games.values().filter(|r| !r.writing) {
            refresh.cancel.send_replace(true);
        }
    }
}

/// Ends the game's refresh however its task ends.
struct Ended {
    inner: Arc<Inner>,
    id: Uuid,
}

impl Drop for Ended {
    fn drop(&mut self) {
        self.inner.refreshes.lock().games.remove(&self.id);
    }
}

/// What is known before the provider is asked.
struct Asked {
    capability: String,
    provider: String,
    canonical_id: CanonicalId,
    title: String,
    staging: Staging,
}

async fn refresh(inner: Arc<Inner>, id: Uuid, options: RefreshOptions) -> Result<RefreshResult> {
    let signal = inner.refreshes.begin(id)?;
    let _ended = Ended {
        inner: Arc::clone(&inner),
        id,
    };
    let folder = inner.data_dir.join(STAGING_FOLDER).join(id.to_string());
    let outcome = ask_and_write(&inner, id, options, signal, &folder).await;
    // Left behind, it is removed by the next refresh or the next open.
    let _ = tokio::task::spawn_blocking(move || fs::remove_dir_all(folder)).await;
    outcome
}

async fn ask_and_write(
    inner: &Arc<Inner>,
    id: Uuid,
    options: RefreshOptions,
    signal: CancelSignal,
    folder: &Path,
) -> Result<RefreshResult> {
    let (shared, path) = (Arc::clone(inner), folder.to_path_buf());
    let asked = tokio::task::spawn_blocking(move || prepare(&shared, id, &path)).await??;
    let request = DescribeRequest {
        canonical_id: asked.canonical_id,
        title: asked.title,
        language: options.language.unwrap_or_else(|| LANGUAGE.to_owned()),
        staging_dir: asked.staging.dir.clone(),
    };
    let answer = inner
        .sidecars
        .run_describe(&asked.capability, request, signal.clone())
        .await;
    // A provider may answer all the same.
    if signal.is_cancelled() {
        return Err(LibraryError::MetadataCancelled.into());
    }
    let description = answer.map_err(|e| provider_failure(e, &asked.provider))?;

    let (shared, replace) = (Arc::clone(inner), options.replace);
    tokio::task::spawn_blocking(move || {
        let proposal = check(description, &asked.staging)?;
        write(&shared, id, asked.provider, proposal, replace)
    })
    .await?
}

/// Finds the provider and empties the game's staging folder.
fn prepare(inner: &Inner, id: Uuid, folder: &Path) -> Result<Asked> {
    let game = inner.store.game(id)?.ok_or_else(|| game_not_found(id))?;
    let namespace = game.canonical_id.namespace();
    let capability = format!("metadata:{namespace}");
    let connectivity = inner.connectivity.borrow().clone();
    let registry = inner.manager.registry(&connectivity)?;
    let found = registry.metadata.into_iter().find(|d| d.key == capability);
    let provider = found
        .ok_or_else(|| LibraryError::NoMetadataProvider(namespace.to_owned()))?
        .extension_id;

    let staging = emptied(folder).map_err(StoreError::from)?;
    Ok(Asked {
        capability,
        provider,
        canonical_id: game.canonical_id,
        title: game.title,
        staging,
    })
}

fn emptied(folder: &Path) -> io::Result<Staging> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    fs::create_dir_all(folder)?;
    Ok(Staging {
        dir: absolute(folder)?,
        real: fs::canonicalize(folder)?,
    })
}

fn write(
    inner: &Inner,
    id: Uuid,
    provider: String,
    proposal: Proposal,
    replace: bool,
) -> Result<RefreshResult> {
    // Or another call could remove the files this one has copied and not yet recorded.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    if inner.store.game(id)?.is_none() {
        return Err(game_not_found(id).into());
    }
    let old = inner.store.achievements(id)?;
    if !inner.refreshes.start_writing(id) {
        return Err(LibraryError::MetadataCancelled.into());
    }

    let folder = inner.media_root().join(id.to_string());
    let written = apply(inner, id, &provider, proposal, &old, replace);
    // Also after a failure, so that copies the record never named are not left behind.
    prune(inner, id, &folder);
    let (game, skipped) = written?;
    inner.changed(id);
    Ok(RefreshResult {
        game: inner.viewed(game),
        provider,
        skipped,
    })
}

/// Copies the files and writes the record and the achievements. Returns the record and what
/// was skipped.
fn apply(
    inner: &Inner,
    id: Uuid,
    provider: &str,
    proposal: Proposal,
    old: &[Achievement],
    replace: bool,
) -> Result<(GameEntity, Vec<String>)> {
    let Proposal {
        metadata,
        artwork,
        media: rich,
        actions,
        save_paths,
        available_version,
        dlc,
        achievements,
        hidden_sent,
        mut skipped,
    } = proposal;
    let folder = inner.media_root().join(id.to_string());
    let artwork = media::copy(&folder, &id.to_string(), artwork)?;
    let (logo, shots, trailers) = refresh_media::copy(&folder, &id.to_string(), rich)?;
    let dlc = dlc::copy(&folder, id, dlc)?;
    let achievements = achievements::copy(&folder, id, achievements)?;

    let marker = inner.restore_marker(id);
    let now = Utc::now();
    let (left, game) = inner.store.edit_game(id, |game| {
        if let Some(incoming) = metadata {
            game.metadata = merge::metadata(&game.metadata, incoming, provider, now, replace);
        }
        game.artwork = merge::artwork(&game.artwork, artwork, replace);
        merge::rich_media(&mut game.artwork, (logo, shots, trailers), replace);
        game.dlc = merge::dlc(&game.dlc, dlc, replace);
        if available_version.is_some() {
            game.available_version = available_version;
        }
        let pending = marker.try_exists()?;
        merge::launch_details(game, actions, save_paths, replace, pending)
    })?;
    if !achievements.is_empty() {
        let defined: Vec<_> = old.iter().map(|a| a.definition.clone()).collect();
        let merged = merge::achievements(&defined, achievements, &hidden_sent, replace);
        if let Err(error) = inner.store.set_achievements(id, &merged) {
            // The record is already written.
            inner.changed(id);
            return Err(error.into());
        }
    }
    skipped.extend(left);
    Ok((game, skipped))
}

/// Removes what the record no longer names, or never came to name. A record that can't be
/// read leaves the files where they are.
fn prune(inner: &Inner, id: Uuid, folder: &Path) {
    let Ok(Some(game)) = inner.store.game(id) else {
        return;
    };
    media::prune_images(folder, &game.artwork);
    dlc::prune_headers(folder, &game.dlc);
    if let Ok(defined) = inner.store.achievements(id) {
        let defined: Vec<_> = defined.into_iter().map(|a| a.definition).collect();
        achievements::prune_icons(folder, &defined);
    }
}

#[cfg(test)]
#[path = "refresh_tests.rs"]
mod tests;
