//! `set_avatar`, `clear_avatar` and `avatar` (`docs/reference/engine/documents.md`). The
//! bytes are a blob named by their BLAKE3 hash, which the profile names; they sync as a blob
//! and never travel inside a document. Since 0.1.0-beta.11.

use std::sync::Arc;

use lapis_domain::{AvatarRef, inspect_avatar};
use lapis_fs::BlobStore;

use super::codes::DocumentError;
use super::dto::AvatarDto;
use super::own_profile::{load_own, publish_profile};
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::IdentityStateKind;
use crate::user_identity::api::require_ready;
use crate::user_identity::view::IdentityView;
use crate::{EngineEvent, LapisEngine, Result};

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn set_avatar(inner: &Inner, bytes: Vec<u8>) -> Result<AvatarDto, DocumentError> {
    let view = require_ready(inner)?;
    let info = inspect_avatar(&bytes)?;
    let now = inner.documents.now_ms();
    if load_own(&inner.store, &view, now)?.is_none() {
        // The avatar belongs to a profile, which has a name.
        return Err(DocumentError::Invalid {
            paths: vec!["/displayName".to_owned()],
        });
    }
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    let (hash, _) = blobs.put_bytes(&bytes)?;
    let named = AvatarRef {
        hash: hash.clone(),
        format: info.format,
        size: info.size,
    };
    publish_profile(inner, &view, |profile| profile.avatar = Some(named))?;
    inner.documents.note_avatar(&hash);
    Ok(AvatarDto {
        hash,
        format: info.format,
        size: info.size,
        width: info.width,
        height: info.height,
    })
}

fn clear_avatar(inner: &Inner) -> Result<(), DocumentError> {
    let view = require_ready(inner)?;
    let now = inner.documents.now_ms();
    let has_avatar = load_own(&inner.store, &view, now)?.is_some_and(|(p, _)| p.avatar.is_some());
    if has_avatar {
        publish_profile(inner, &view, |profile| profile.avatar = None)?;
    }
    Ok(())
}

fn avatar(inner: &Inner, hash: &str) -> Result<Vec<u8>, DocumentError> {
    require_ready(inner)?;
    let now = inner.documents.now_ms();
    inner.documents.assembly().sweep(now);
    if !is_hash(hash) || !inner.store.avatar_known(hash)? {
        return Err(DocumentError::AvatarUnknown);
    }
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    if !blobs.contains(hash) {
        return Err(DocumentError::AvatarUnknown);
    }
    let bytes = blobs.read_verified(hash)?;
    inspect_avatar(&bytes)?;
    Ok(bytes)
}

/// The own avatar named by the newest profile, when its bytes are held and the host was not
/// told so yet.
fn arrived(inner: &Inner, view: &IdentityView) -> Result<bool, DocumentError> {
    let now = inner.documents.now_ms();
    let named = load_own(&inner.store, view, now)?.and_then(|(profile, _)| profile.avatar);
    let Some(named) = named else { return Ok(false) };
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    Ok(blobs.contains(&named.hash) && inner.documents.note_avatar(&named.hash))
}

/// A blob arrived: tells the host when it is the avatar the own profile names, because
/// `avatar(hash)` fails with `avatar.unknown` until then.
pub(crate) async fn avatar_arrived(inner: &Arc<Inner>) {
    let news = blocking(inner, |inner| {
        let Ok(view) = require_ready(inner) else {
            return Ok(false);
        };
        Ok(arrived(inner, &view).unwrap_or(false))
    })
    .await;
    if news.unwrap_or(false) {
        inner.publish(EngineEvent::IdentityChanged {
            state: IdentityStateKind::Ready,
        });
    }
}

impl LapisEngine {
    /// Sets the avatar of the profile to a PNG or WebP image: at most 256 KiB and 512 by 512
    /// pixels, checked from its header and never decoded. The profile must exist
    /// (`document.invalid` at `/displayName` otherwise); a bad image is `avatar.invalid` with
    /// `data.reason`, and nothing is written. Since 0.1.0-beta.11.
    pub async fn set_avatar(&self, bytes: Vec<u8>) -> Result<AvatarDto> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| Ok(set_avatar(inner, bytes)?)).await
        })
        .await
    }

    /// Publishes the profile without an avatar. Nothing happens when there is none. The
    /// image stays on disk until the blob collector removes it. Since 0.1.0-beta.11.
    pub async fn clear_avatar(&self) -> Result<()> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, |inner| Ok(clear_avatar(inner)?)).await
        })
        .await
    }

    /// The bytes of an avatar by hash: the own one or a friend's, and only those; any other
    /// hash is `avatar.unknown`, as is one whose bytes have not arrived yet. Since
    /// 0.1.0-beta.11.
    pub async fn avatar(&self, hash: &str) -> Result<Vec<u8>> {
        let hash = hash.to_owned();
        self.blocking(move |inner| Ok(avatar(inner, &hash)?)).await
    }
}
