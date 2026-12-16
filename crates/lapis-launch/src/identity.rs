//! The player's store accounts, as stored in settings.

use std::collections::BTreeSet;

pub use lapis_domain::store_identity_key;
use lapis_domain::{GameEntity, STORE_IDENTITY_PREFIX, SettingKey, StoreIdentity};
use lapis_saves::StoreUsers;
use lapis_store::Store;
use uuid::Uuid;

use crate::Result;

/// The setting holding the identity `game_id` itself reported on `platform`. Under the
/// same prefix as the host's, so the log hides it alike.
pub fn game_identity_key(platform: &str, game_id: Uuid) -> SettingKey<StoreIdentity> {
    let suffix = format!("{}@{game_id}", platform.to_lowercase());
    SettingKey::scoped(&STORE_IDENTITY_PREFIX, suffix)
}

/// The accounts `game`'s save paths can name: of its canonical id's namespace and of every
/// store a rule names. The host's identity counts; what the game reported stands in only
/// where the host set none.
pub(crate) fn store_users(store: &Store, game: &GameEntity) -> Result<StoreUsers> {
    let default_store = game.canonical_id.namespace().to_owned();
    let mut platforms = BTreeSet::from([default_store.clone()]);
    let named = game.save_paths.iter().filter_map(|r| r.store.as_deref());
    platforms.extend(named.map(str::to_lowercase));

    let mut identities = Vec::new();
    for platform in &platforms {
        let mut identity = store.setting(&store_identity_key(platform))?;
        if identity.is_none() {
            identity = store.setting(&game_identity_key(platform, game.id))?;
        }
        identities.extend(identity);
    }
    Ok(StoreUsers {
        default_store,
        identities,
    })
}
