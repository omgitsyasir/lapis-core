//! The player's store accounts, as stored in settings.

use std::collections::BTreeSet;

use lapis_domain::GameEntity;
pub use lapis_domain::store_identity_key;
use lapis_saves::StoreUsers;
use lapis_store::Store;

use crate::Result;

/// The accounts `game`'s save paths can name: of its canonical id's namespace and of every
/// store a rule names.
pub(crate) fn store_users(store: &Store, game: &GameEntity) -> Result<StoreUsers> {
    let default_store = game.canonical_id.namespace().to_owned();
    let mut platforms = BTreeSet::from([default_store.clone()]);
    let named = game.save_paths.iter().filter_map(|r| r.store.as_deref());
    platforms.extend(named.map(str::to_lowercase));

    let mut identities = Vec::new();
    for platform in &platforms {
        identities.extend(store.setting(&store_identity_key(platform))?);
    }
    Ok(StoreUsers {
        default_store,
        identities,
    })
}
