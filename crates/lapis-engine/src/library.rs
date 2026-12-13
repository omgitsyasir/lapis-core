//! Games, emulator templates, config profiles and what can be reached.

use std::sync::atomic::Ordering;

use lapis_domain::{CapabilityContext, ConfigProfile, ConnectivityState, GameEntity};
use lapis_launch::{EmulatorTemplate, emulator_setting_key};
use uuid::Uuid;

use crate::engine::Inner;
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
        self.blocking(move |inner| Ok(inner.store.set_config_profiles(game_id, &profiles)?))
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

fn capability_context(inner: &Inner) -> CapabilityContext {
    CapabilityContext {
        connectivity: inner.connectivity.borrow().clone(),
        p2p_available: inner.p2p_available.load(Ordering::SeqCst),
        ..CapabilityContext::default()
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
