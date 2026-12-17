//! `my_documents` (`docs/reference/engine/documents.md`). Since 0.1.0-beta.11.

use super::codes::DocumentError;
use super::dto::MyDocuments;
use super::own_profile::load_own;
use super::stats_build::current_stats;
use crate::engine::Inner;
use crate::user_identity::api::require_ready;
use crate::{LapisEngine, Result};

fn read(inner: &Inner) -> Result<MyDocuments, DocumentError> {
    let view = require_ready(inner)?;
    let profile = load_own(&inner.store, &view, inner.documents.now_ms())?;
    let (presence, published) = inner.documents.published();
    let published_at_ms = [
        presence.as_ref().map(|p| p.issued_at_ms),
        published.as_ref().map(|s| s.issued_at_ms),
    ]
    .into_iter()
    .flatten()
    .max();
    Ok(MyDocuments {
        profile: profile.map(|(payload, _)| payload),
        presence,
        stats: match published {
            Some(stats) => stats,
            None => current_stats(inner)?,
        },
        published_at_ms,
    })
}

impl LapisEngine {
    /// What this user publishes about themselves: the profile, the presence and the stats.
    /// The profile is absent until `set_profile`, the presence until one is published, and
    /// the stats are the last published or what they are now. Needs a ready identity.
    /// Since 0.1.0-beta.11.
    pub async fn my_documents(&self) -> Result<MyDocuments> {
        self.blocking(|inner| Ok(read(inner)?)).await
    }
}
