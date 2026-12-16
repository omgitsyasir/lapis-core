//! What each game overrides of an extension's config: its `gameSettingsSchema` settings,
//! stored as synced ops (`protocol/v1/lapis-sync.md` §3.8).

use lapis_domain::overlay_settings;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::engine::Inner;
use crate::{EngineEvent, LapisEngine, Result};

impl LapisEngine {
    /// The settings game `game_id` has set for extension `extension_id` (any case): only the
    /// keys that were set, `{}` initially. Keys merged from another device's newer version
    /// are returned as they are. Errors: `game.notFound`, `extension.notFound`.
    pub async fn game_extension_settings(
        &self,
        game_id: Uuid,
        extension_id: &str,
    ) -> Result<Map<String, Value>> {
        let extension_id = extension_id.to_owned();
        self.blocking(move |inner| {
            let id = inner.manager.recorded_id(&extension_id)?;
            Ok(inner.store.game_extension_settings(game_id, &id)?)
        })
        .await
    }

    /// Replaces all settings of game `game_id` for extension `extension_id` with `values` and
    /// returns them; `{}` clears them. Only the keys that differ from the stored ones are
    /// checked against the extension's `gameSettingsSchema` and written as ops, so a value
    /// merged from a newer version can be sent back unchanged. Emits
    /// `gameExtensionSettingsChanged` when something was written. Errors: `game.notFound`,
    /// `extension.notFound`, `extension.noGameSettings`, `extension.invalidGameSettings`
    /// (`data.paths` lists the failing JSON pointers).
    pub async fn set_game_extension_settings(
        &self,
        game_id: Uuid,
        extension_id: &str,
        values: Map<String, Value>,
    ) -> Result<Map<String, Value>> {
        let extension_id = extension_id.to_owned();
        self.blocking(move |inner| {
            let stored = inner
                .store
                .game_extension_settings(game_id, &extension_id)?;
            let id = inner
                .manager
                .check_game_settings(&extension_id, &stored, &values)?;
            let write = inner
                .store
                .set_game_extension_settings(game_id, &id, &values)?;
            if write.changed {
                inner.publish(EngineEvent::GameExtensionSettingsChanged {
                    game_id,
                    extension_id: id,
                });
            }
            Ok(write.values)
        })
        .await
    }

    /// What extension `extension_id` is given for game `game_id`: its non-secret config with
    /// the `configSchema` defaults filled in, overlaid per top-level key by the game's
    /// settings (a `null` overlays as `null`, an array or object replaces the whole value).
    /// Errors: `game.notFound`, `extension.notFound`.
    pub async fn effective_game_extension_settings(
        &self,
        game_id: Uuid,
        extension_id: &str,
    ) -> Result<Map<String, Value>> {
        let extension_id = extension_id.to_owned();
        self.blocking(move |inner| {
            effective_game_extension_settings_in(inner, game_id, &extension_id)
        })
        .await
    }
}

/// [`LapisEngine::effective_game_extension_settings`] for code that holds the inner state
/// and is already off the async threads.
pub(crate) fn effective_game_extension_settings_in(
    inner: &Inner,
    game_id: Uuid,
    extension_id: &str,
) -> Result<Map<String, Value>> {
    let (id, config) = inner.manager.plain_config(extension_id)?;
    let own = inner.store.game_extension_settings(game_id, &id)?;
    Ok(overlay_settings(config, &own))
}

#[cfg(test)]
#[path = "game_settings_tests.rs"]
pub(crate) mod tests;
