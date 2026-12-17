//! `set_profile` (`docs/reference/engine/documents.md`). Since 0.1.0-beta.11.

use super::codes::DocumentError;
use super::dto::{ProfileDto, ProfileInput};
use super::own_profile::publish_profile;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::api::require_ready;
use crate::{LapisEngine, Result};

fn set_profile(inner: &Inner, input: ProfileInput) -> Result<ProfileDto, DocumentError> {
    let view = require_ready(inner)?;
    publish_profile(inner, &view, |profile| {
        profile.display_name = input.display_name;
        profile.status_text = input.status_text.unwrap_or_default();
        profile.accent = input.accent;
    })
}

impl LapisEngine {
    /// Publishes a new version of the user's profile with this name, status and accent; the
    /// avatar, the store ids and the relay settings are kept. Needs a ready identity
    /// (`identity.none`, `identity.revoked`); an invalid member is `document.invalid` with
    /// `data.paths`, and nothing is written. Since 0.1.0-beta.11.
    pub async fn set_profile(&self, input: ProfileInput) -> Result<ProfileDto> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| Ok(set_profile(inner, input)?)).await
        })
        .await
    }
}
