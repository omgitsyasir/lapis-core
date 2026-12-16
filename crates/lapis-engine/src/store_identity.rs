//! Reading back who the player is on each store.

use lapis_domain::{STORE_IDENTITY_PREFIX, SettingKey, StoreIdentity};
use lapis_launch::store_identity_key;

use crate::saves::platform;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The identity the player set on `platform` (any case) with
    /// [`set_store_identity`](Self::set_store_identity), if any. What a game reported about
    /// itself is never returned. A name that isn't a platform is `saves.invalidIdentity`.
    pub async fn store_identity(&self, platform_name: &str) -> Result<Option<StoreIdentity>> {
        let name = platform_name.to_owned();
        self.blocking(move |inner| {
            let key = store_identity_key(&platform(&name)?);
            Ok(inner.store.setting(&key)?)
        })
        .await
    }

    /// Every identity the player set, one per platform, sorted by platform. Identities games
    /// reported are left out.
    pub async fn store_identities(&self) -> Result<Vec<StoreIdentity>> {
        self.blocking(move |inner| {
            let mut identities = Vec::new();
            for name in inner.store.setting_keys(&STORE_IDENTITY_PREFIX, "")? {
                // Only what a game reported has a game in its key.
                if name.suffix().contains('@') {
                    continue;
                }
                let key =
                    SettingKey::<StoreIdentity>::scoped(&STORE_IDENTITY_PREFIX, name.suffix());
                if let Some(identity) = inner.store.setting(&key)? {
                    identities.push(identity);
                }
            }
            identities.sort_by(|a, b| a.platform.cmp(&b.platform));
            Ok(identities)
        })
        .await
    }
}

#[cfg(test)]
#[path = "store_identity_tests.rs"]
mod tests;
