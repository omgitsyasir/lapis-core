//! Games, emulator templates, config profiles and what can be reached.

use std::sync::atomic::Ordering;

use lapis_domain::{CapabilityContext, ConfigProfile, ConnectivityState, GameEntity, Permission};
use lapis_fs::BlobStore;
use lapis_launch::{EmulatorTemplate, emulator_setting_key};
use lapis_saves::profile_blobs;
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_state::fill_sync;
use crate::{EngineEvent, LapisEngine, Result};

impl LapisEngine {
    /// Every game by title, with what can be done with it right now.
    pub async fn games(&self) -> Result<Vec<GameEntity>> {
        self.blocking(|inner| {
            let context = capability_context(inner);
            let mut games = inner.store.games()?;
            for game in &mut games {
                game.refresh_capabilities(&context);
            }
            fill_sync(inner, &mut games);
            Ok(games)
        })
        .await
    }

    pub async fn game(&self, id: Uuid) -> Result<Option<GameEntity>> {
        self.blocking(move |inner| {
            let context = capability_context(inner);
            let game = inner.store.game(id)?;
            Ok(game.map(|mut game| {
                game.refresh_capabilities(&context);
                fill_sync(inner, std::slice::from_mut(&mut game));
                game
            }))
        })
        .await
    }

    pub async fn emulator_template(&self, system: &str) -> Result<Option<EmulatorTemplate>> {
        let key = emulator_setting_key(system);
        self.blocking(move |inner| Ok(inner.store.setting(&key)?))
            .await
    }

    /// How ROMs of `system` are run.
    pub async fn set_emulator_template(
        &self,
        system: &str,
        template: EmulatorTemplate,
    ) -> Result<()> {
        let key = emulator_setting_key(system);
        self.blocking(move |inner| Ok(inner.store.set_setting(&key, &template)?))
            .await
    }

    /// Replaces the game's config profiles and nothing else of its record.
    pub async fn set_config_profiles(
        &self,
        game_id: Uuid,
        profiles: Vec<ConfigProfile>,
    ) -> Result<()> {
        self.blocking(move |inner| {
            let blobs = BlobStore::in_data_dir(&inner.data_dir);
            let copies = profile_blobs(&inner.data_dir, &blobs, game_id, &profiles)?;
            Ok(inner
                .store
                .set_config_profiles(game_id, &profiles, &copies)?)
        })
        .await
    }

    /// What the host found it can reach; capabilities and extensions follow it.
    pub async fn set_connectivity(&self, state: ConnectivityState) -> Result<()> {
        self.run(|inner| async move {
            let changed = inner.connectivity.send_if_modified(|current| {
                let changed = *current != state;
                *current = state;
                changed
            });
            if changed {
                inner.publish(EngineEvent::ConnectivityChanged);
            }
            Ok(())
        })
        .await
    }

    /// Whether the lapis-p2p daemon can be reached, which the host knows and calls this
    /// with. It drives `can_share_p2p`; a real change is announced as `ConnectivityChanged`.
    pub async fn set_p2p_available(&self, available: bool) -> Result<()> {
        self.run(|inner| async move {
            let before = inner.p2p_available.swap(available, Ordering::SeqCst);
            if before != available {
                inner.publish(EngineEvent::ConnectivityChanged);
            }
            Ok(())
        })
        .await
    }
}

/// What's reachable now. A Remote counts for `sync_remote` when an instance of it carries
/// `saves` and it is in the registry (enabled, sound and present; one asking for `server`
/// only while the server is online); `server_remote` is any such Remote, instance or not. A
/// registry that can't be read counts as no Remote.
pub(crate) fn capability_context(inner: &Inner) -> CapabilityContext {
    let connectivity = inner.connectivity.borrow().clone();
    let remote = inner
        .manager
        .registry(&connectivity)
        .map(|registry| registry.remote)
        .unwrap_or_default();
    CapabilityContext {
        sync_remote: inner.remotes.carries_saves(&remote),
        server_remote: remote
            .iter()
            .any(|d| d.permissions.contains(&Permission::Server)),
        p2p_available: inner.p2p_available.load(Ordering::SeqCst),
        connectivity,
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
