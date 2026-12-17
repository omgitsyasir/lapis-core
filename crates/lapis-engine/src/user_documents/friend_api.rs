//! `friend_documents` (`docs/reference/engine/documents.md`): what a friend last published, as
//! the cache holds it. Since 0.1.0-beta.11.

use lapis_domain::{PresencePayload, ProfilePayload, StatsPayload, UserId};
use lapis_fs::BlobStore;
use lapis_store::{DocRow, StoreError};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::codes::DocumentError;
use super::friend_dto::{FriendDocuments, FriendPresence, FriendProfile, FriendStats};
use crate::engine::Inner;
use crate::friends::gate;
use crate::user_identity::api::require_ready;
use crate::{LapisEngine, Result};

fn typed<T: DeserializeOwned>(row: &DocRow) -> Result<T, DocumentError> {
    Ok(serde_json::from_value(row.doc.clone()).map_err(StoreError::from)?)
}

fn profile(inner: &Inner, user: &UserId, row: &DocRow) -> Result<FriendProfile, DocumentError> {
    let payload: ProfilePayload = typed(row)?;
    let held = inner.store.peer_avatar(user)?;
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    let avatar_hash = payload
        .avatar
        .map(|avatar| avatar.hash)
        .filter(|hash| held.is_some_and(|held| held.hash == *hash) && blobs.contains(hash));
    Ok(FriendProfile {
        version: payload.version,
        issued_at_ms: payload.issued_at_ms,
        display_name: payload.display_name,
        status_text: payload.status_text,
        avatar_hash,
        accent: payload.accent,
        store_ids: payload.store_ids,
        received_at_ms: row.received_at_ms,
    })
}

/// The profile last received from `user`, if any.
pub(crate) fn cached_profile(
    inner: &Inner,
    user: &UserId,
) -> Result<Option<FriendProfile>, DocumentError> {
    let row = inner.store.document(user, "profile")?;
    row.map(|row| profile(inner, user, &row)).transpose()
}

fn presence(row: &DocRow) -> Result<FriendPresence, DocumentError> {
    if row.doc.get("hint").and_then(Value::as_bool) == Some(true) {
        let seen = row.doc.get("lastSeenMs").and_then(Value::as_i64);
        return Ok(FriendPresence {
            state: None,
            game: None,
            last_seen_ms: seen.unwrap_or(row.issued_at_ms),
            devices: None,
            received_at_ms: row.received_at_ms,
        });
    }
    let payload: PresencePayload = typed(row)?;
    Ok(FriendPresence {
        state: Some(payload.state),
        game: payload.game,
        last_seen_ms: payload.last_seen_ms,
        devices: payload.devices,
        received_at_ms: row.received_at_ms,
    })
}

fn read(inner: &Inner, user_id: &str) -> Result<FriendDocuments, DocumentError> {
    require_ready(inner)?;
    let user = UserId::parse(user_id).map_err(|_| DocumentError::FriendsUnknown)?;
    if inner.store.peer_key(&user)?.is_none() || gate::blocked(&inner.store, &user)? {
        return Err(DocumentError::FriendsUnknown);
    }
    let mut found = FriendDocuments::default();
    for row in inner.store.documents_of(&user)? {
        match row.kind.as_str() {
            "profile" => found.profile = Some(profile(inner, &user, &row)?),
            "presence" => found.presence = Some(presence(&row)?),
            "stats" => {
                let stats: StatsPayload = typed(&row)?;
                found.stats = Some(FriendStats {
                    stats,
                    received_at_ms: row.received_at_ms,
                });
            }
            _ => continue,
        }
        if found.updated_at_ms.is_none_or(|at| row.received_at_ms > at) {
            found.updated_at_ms = Some(row.received_at_ms);
            found.via_relay = row.via_relay;
        }
    }
    Ok(found)
}

impl LapisEngine {
    /// The profile, presence and stats a friend published, as last received. `friends.unknown`
    /// for a user who is not a friend. Needs a ready identity. Since 0.1.0-beta.11.
    pub async fn friend_documents(&self, user_id: &str) -> Result<FriendDocuments> {
        let user = user_id.to_owned();
        self.blocking(move |inner| Ok(read(inner, &user)?)).await
    }
}
