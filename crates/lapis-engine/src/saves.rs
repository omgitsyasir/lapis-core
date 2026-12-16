//! Saves outside a launch.

use lapis_domain::{
    STORE_IDENTITY_PREFIX, SaveLineageEntry, SnapshotCategory, StoreIdentity, is_store_id,
};
use lapis_launch::store_identity_key;
use lapis_saves::SnapshotStore;
use uuid::Uuid;

use crate::error::LibraryError;
use crate::sync_saves::restorable;
use crate::{
    ConflictReason, EngineEvent, LapisEngine, LaunchRequestDto, PreUpdateSnapshot, RestoreResult,
    Result, SaveChange, SnapshotResult,
};

/// The most characters a save's label may have.
const MAX_LABEL: usize = 200;

impl LapisEngine {
    /// Records the saves as they are now. `request` says which game and how it would be run,
    /// which decides where its saves are.
    pub async fn snapshot_saves(&self, request: LaunchRequestDto) -> Result<SnapshotResult> {
        self.run(|inner| async move {
            let game_id = request.game_id;
            let taken = inner.launcher.snapshot_saves(request.into()).await?;
            let result = SnapshotResult::from(taken);
            if let Some(save_id) = result.conflict_copy.clone() {
                let reason = ConflictReason::ConflictCopy;
                inner.publish(EngineEvent::conflict(game_id, reason, Some(save_id)));
            }
            if result.change == SaveChange::ChangedOutside {
                let reason = ConflictReason::ChangedOutside;
                let save_id = result.fingerprint.clone();
                inner.publish(EngineEvent::conflict(game_id, reason, save_id));
            }
            Ok(result)
        })
        .await
    }

    /// Pins the saves as they are, before something changes the install, and tags that state
    /// in the save history with `reason` (updaters pass `preUpdate`).
    ///
    /// Any future updater MUST call this before it changes the install. It is refused while
    /// the game runs (`game.running`) or is not installed here, and then records nothing. When
    /// the saves are unchanged the newest state is reused: it gets `reason` only if it has none
    /// yet, a reason already there is never overwritten, and its id is returned either way.
    pub async fn snapshot_before_update(
        &self,
        game_id: Uuid,
        reason: &str,
    ) -> Result<PreUpdateSnapshot> {
        if !is_reason(reason) {
            return Err(LibraryError::InvalidReason.into());
        }
        let reason = reason.to_owned();
        let request = LaunchRequestDto {
            game_id,
            ..Default::default()
        };
        let taken = self.snapshot_saves(request).await?;
        let Some(save_id) = taken.fingerprint.clone() else {
            return Ok(PreUpdateSnapshot {
                save_id: None,
                change: taken.change,
                reason,
            });
        };
        let (tagged, tag) = (save_id.clone(), reason.clone());
        self.blocking(move |inner| {
            let entry = inner.store.save_entry(game_id, &tagged)?;
            if entry.is_some_and(|e| e.reason.is_none()) {
                inner.store.set_save_reason(game_id, &tagged, Some(&tag))?;
                inner.changed(game_id);
            }
            Ok(())
        })
        .await?;
        Ok(PreUpdateSnapshot {
            save_id: Some(save_id),
            change: taken.change,
            reason,
        })
    }

    /// Puts an earlier save state back, keeping the one it replaces.
    pub async fn restore_saves(
        &self,
        request: LaunchRequestDto,
        save_id: &str,
    ) -> Result<RestoreResult> {
        let save_id = save_id.to_owned();
        self.run(|inner| async move {
            let game_id = request.game_id;
            // A node of another device's history is fetched first.
            let save_id = restorable(&inner, game_id, save_id).await?;
            let report = inner
                .launcher
                .restore_saves(request.into(), &save_id)
                .await?;
            let result = RestoreResult::from(report);
            if result.diverged {
                let reason = ConflictReason::Diverged;
                let save_id = result.preserved.clone();
                inner.publish(EngineEvent::conflict(game_id, reason, save_id));
            }
            Ok(result)
        })
        .await
    }

    /// The recorded save states of a game, newest first. `categories` lists what each
    /// snapshot held when its manifest is readable here; `[]` otherwise.
    pub async fn save_history(&self, game_id: Uuid, limit: u32) -> Result<Vec<SaveLineageEntry>> {
        self.blocking(move |inner| {
            let mut history = inner.store.save_history(game_id, limit)?;
            let snapshots = SnapshotStore::new(&inner.data_dir.join("save-snapshots"), game_id);
            for entry in &mut history {
                entry.categories = categories(&snapshots, &entry.save_id);
            }
            Ok(history)
        })
        .await
    }

    /// Names a recorded save state; `None` or a blank name takes the name away.
    pub async fn set_save_label(
        &self,
        game_id: Uuid,
        save_id: &str,
        label: Option<String>,
    ) -> Result<()> {
        let save_id = save_id.to_owned();
        self.blocking(move |inner| {
            let label = label.as_deref().map(str::trim).filter(|l| !l.is_empty());
            if label.is_some_and(|l| l.chars().count() > MAX_LABEL) {
                return Err(LibraryError::InvalidLabel.into());
            }
            inner.store.set_save_label(game_id, &save_id, label)?;
            inner.changed(game_id);
            Ok(())
        })
        .await
    }

    /// Records who the player is on a store, which fills `{StoreUserId}` and
    /// `{StoreAccountId}` in save paths.
    pub async fn set_store_identity(&self, mut identity: StoreIdentity) -> Result<()> {
        self.blocking(move |inner| {
            identity.platform = platform(&identity.platform)?;
            let invalid = LibraryError::InvalidIdentity;
            if !is_store_id(&identity.user_id) {
                return Err(invalid("the user id can't be part of a path").into());
            }
            let account = identity.account_id.as_deref();
            if !account.is_none_or(is_store_id) {
                return Err(invalid("the account id can't be part of a path").into());
            }
            let key = store_identity_key(&identity.platform);
            Ok(inner.store.set_setting(&key, &identity)?)
        })
        .await
    }

    /// Forgets who the player is on a store, what games reported included.
    pub async fn clear_store_identity(&self, store: &str) -> Result<()> {
        let store = store.to_owned();
        self.blocking(move |inner| {
            let key = store_identity_key(&platform(&store)?);
            inner.store.remove_setting(&key)?;
            let reported_by_games = format!("{}@", key.suffix());
            for reported in inner
                .store
                .setting_keys(&STORE_IDENTITY_PREFIX, &reported_by_games)?
            {
                inner.store.remove_setting(&reported)?;
            }
            Ok(())
        })
        .await
    }
}

/// `^[a-z][A-Za-z0-9]{0,31}$`.
fn is_reason(reason: &str) -> bool {
    let mut chars = reason.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && reason.len() <= 32
        && chars.all(|c| c.is_ascii_alphanumeric())
}

/// A canonical id namespace, lowercased.
pub(crate) fn platform(name: &str) -> Result<String, LibraryError> {
    if !is_platform(name) {
        return Err(LibraryError::InvalidIdentity(
            "a platform is letters, digits and '-'",
        ));
    }
    Ok(name.to_ascii_lowercase())
}

/// `[a-z0-9-]+`, in either case.
pub(crate) fn is_platform(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The distinct categories of the snapshot's files, save first; `[]` when it can't be read.
fn categories(snapshots: &SnapshotStore, save_id: &str) -> Vec<SnapshotCategory> {
    let Ok(snapshot) = snapshots.load(save_id) else {
        return Vec::new();
    };
    let mut found: Vec<SnapshotCategory> = snapshot.files.iter().map(|f| f.category).collect();
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
