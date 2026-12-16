//! A game's `Running` state, claimed and released atomically, and the launch's other
//! narrow writes.

use lapis_domain::{ConfigProfile, CoreError, GameEntity, GameState, OverlayState, ProfileBlobs};
use uuid::Uuid;

use crate::codec::{enum_to_text, time_to_text};
use crate::game_rows::ensure_install_row;
use crate::games::game_in;
use crate::profile_ops::profile_ops_in;
use crate::uninstall::not_busy;
use crate::{Result, Store, StoreError};

impl Store {
    /// Moves an `Installed` game to `Running` and returns it. One write transaction, so only
    /// one caller ever gets the game.
    pub fn claim_running(&self, game_id: Uuid) -> Result<GameEntity> {
        let running = enum_to_text("device_installs.state", &GameState::Running)?;

        self.write(|tx| {
            let mut game = game_in(tx, "WHERE id = ?1", &game_id.to_string())?
                .ok_or_else(|| StoreError::not_found("game", game_id))?;
            not_busy(tx, game_id)?;
            match game.state {
                GameState::Installed => {}
                // `can_become` allows staying put, which here would be a second launch.
                GameState::Running | GameState::Suspended => {
                    return Err(StoreError::AlreadyRunning(game_id));
                }
                from => {
                    let to = GameState::Running;
                    return Err(CoreError::InvalidStateTransition { from, to }.into());
                }
            }
            tx.execute(
                "UPDATE device_installs SET state = ?2, state_detail = NULL, updated_at = ?3
                 WHERE game_id = ?1",
                rusqlite::params![
                    game_id.to_string(),
                    running,
                    time_to_text(chrono::Utc::now())
                ],
            )?;
            game.state = GameState::Running;
            game.state_detail = None;
            Ok(game)
        })
    }

    /// Moves a `Running` or `Suspended` game back to `Installed`. False, changing nothing,
    /// in any other state: a game found `Broken` stays so.
    pub fn release_running(&self, game_id: Uuid) -> Result<bool> {
        let running = enum_to_text("device_installs.state", &GameState::Running)?;
        let suspended = enum_to_text("device_installs.state", &GameState::Suspended)?;
        let installed = enum_to_text("device_installs.state", &GameState::Installed)?;

        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE device_installs SET state = ?4, state_detail = NULL, updated_at = ?5
                 WHERE game_id = ?1 AND state IN (?2, ?3)",
                rusqlite::params![
                    game_id.to_string(),
                    running,
                    suspended,
                    installed,
                    time_to_text(chrono::Utc::now())
                ],
            )?;
            Ok(changed > 0)
        })
    }

    /// Records that no overlay is on the game, leaving the rest of the record as stored.
    pub fn clear_overlay(&self, game_id: Uuid) -> Result<()> {
        self.set_overlay(game_id, &OverlayState::default())
    }

    /// Replaces the game's overlay state, leaving the rest of the record as stored.
    pub fn set_overlay(&self, game_id: Uuid, overlay: &OverlayState) -> Result<()> {
        let json = serde_json::to_string(overlay)?;

        self.write(|tx| {
            ensure_install_row(tx, game_id)?;
            tx.execute(
                "UPDATE device_installs SET document = json_set(document, '$.overlay', json(?2)),
                     updated_at = ?3
                 WHERE game_id = ?1",
                rusqlite::params![game_id.to_string(), json, time_to_text(chrono::Utc::now())],
            )?;
            Ok(())
        })
    }

    /// Replaces the game's config profiles, leaving the rest of the record as stored, and
    /// appends their `configProfile` ops in the same transaction. `blobs` holds the stored
    /// copy of each profile file.
    pub fn set_config_profiles(
        &self,
        game_id: Uuid,
        profiles: &[ConfigProfile],
        blobs: &ProfileBlobs,
    ) -> Result<()> {
        let json = serde_json::to_string(profiles)?;

        self.write(|tx| {
            not_busy(tx, game_id)?;
            let changed = tx.execute(
                "UPDATE game_records SET document = json_set(document, '$.configProfiles', json(?2)),
                     updated_at = ?3
                 WHERE id = ?1",
                rusqlite::params![game_id.to_string(), json, time_to_text(chrono::Utc::now())],
            )?;
            if changed == 0 {
                return Err(StoreError::not_found("game", game_id));
            }
            profile_ops_in(tx, game_id, blobs)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use lapis_domain::{ConfigTarget, OverlayLayer};

    use super::*;
    use crate::test_support::game;

    fn stored(store: &Store, state: GameState) -> Uuid {
        let mut entity = game(70);
        entity.state = state;
        store.upsert_game(&entity).unwrap()
    }

    #[test]
    fn claiming_running_succeeds_only_from_installed() {
        for state in GameState::ALL {
            let store = Store::open_in_memory().unwrap();
            let id = stored(&store, state);
            let claimed = store.claim_running(id);
            match state {
                GameState::Installed => {
                    assert_eq!(claimed.unwrap().state, GameState::Running);
                    assert!(matches!(
                        store.claim_running(id),
                        Err(StoreError::AlreadyRunning(game)) if game == id
                    ));
                }
                GameState::Running | GameState::Suspended => {
                    assert!(matches!(claimed, Err(StoreError::AlreadyRunning(_))));
                }
                _ => {
                    assert!(matches!(claimed, Err(StoreError::Domain(_))), "{state:?}");
                    assert_eq!(store.game(id).unwrap().unwrap().state, state);
                }
            }
        }
        let store = Store::open_in_memory().unwrap();
        assert!(matches!(
            store.claim_running(Uuid::new_v4()),
            Err(StoreError::NotFound { .. })
        ));
    }

    #[test]
    fn releasing_leaves_other_states_alone() {
        let store = Store::open_in_memory().unwrap();
        let id = stored(&store, GameState::Installed);
        assert!(!store.release_running(id).unwrap());

        store.claim_running(id).unwrap();
        assert!(store.release_running(id).unwrap());
        assert_eq!(store.game(id).unwrap().unwrap().state, GameState::Installed);

        store.claim_running(id).unwrap();
        store
            .set_game_state(id, GameState::Broken, Some("gone"))
            .unwrap();
        assert!(!store.release_running(id).unwrap());
        assert_eq!(store.game(id).unwrap().unwrap().state, GameState::Broken);
    }

    #[test]
    fn clearing_the_overlay_keeps_the_rest_of_the_record() {
        let store = Store::open_in_memory().unwrap();
        let mut entity = game(70);
        entity.overlay.layers.push(OverlayLayer {
            provider_key: "lapis-emu-steam".into(),
            version: None,
            tree_hash: None,
            applied_at: Utc::now(),
            files: Vec::new(),
        });
        let id = store.upsert_game(&entity).unwrap();

        let mut two = entity.overlay.clone();
        two.layers.push(two.layers[0].clone());
        store.set_overlay(id, &two).unwrap();
        assert_eq!(store.game(id).unwrap().unwrap().overlay, two);

        store.clear_overlay(id).unwrap();

        let after = store.game(id).unwrap().unwrap();
        assert!(after.overlay.layers.is_empty());
        assert_eq!(after.title, entity.title);
        assert!(store.clear_overlay(Uuid::new_v4()).is_err());
    }

    #[test]
    fn setting_config_profiles_changes_nothing_else() {
        let store = Store::open_in_memory().unwrap();
        let id = stored(&store, GameState::Installed);
        store.claim_running(id).unwrap();
        let before = store.game(id).unwrap().unwrap();
        let profiles = [ConfigProfile::new("tv", ConfigTarget::Default)];

        store
            .set_config_profiles(id, &profiles, &ProfileBlobs::new())
            .unwrap();

        let mut expected = before;
        expected.config_profiles = profiles.to_vec();
        assert_eq!(store.game(id).unwrap().unwrap(), expected);
        assert!(matches!(
            store.set_config_profiles(Uuid::new_v4(), &profiles, &ProfileBlobs::new()),
            Err(StoreError::NotFound { .. })
        ));
    }
}
