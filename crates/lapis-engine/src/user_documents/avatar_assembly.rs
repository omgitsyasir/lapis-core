//! Friends' avatars arriving in chunks (`protocol/v1/lapis-identity.md` §11.3): one buffer a
//! user, in memory only, thrown away after 10 minutes. A finished avatar is stored only when
//! the user's newest cached profile names exactly its hash; until then it waits in the buffer,
//! because chunks may arrive before their profile. Since 0.1.0-beta.11.

use std::collections::HashMap;

use lapis_domain::{
    ASSEMBLY_TTL_MS, AVATAR_MAX_BYTES, AvatarProblem, ChunkHeader, UserId, inspect_avatar,
    join_chunks,
};
use lapis_fs::BlobStore;

use super::codes::DocumentError;
use crate::EngineEvent;
use crate::engine::Inner;

/// The most users with an open buffer at once, which bounds the memory at 16 MiB; the oldest
/// buffer makes room.
pub(crate) const MAX_OPEN: usize = 64;

#[derive(Debug)]
struct Buffer {
    hash: String,
    version: String,
    chunks: Vec<Option<Vec<u8>>>,
    size: usize,
    started_ms: i64,
    complete: Option<Vec<u8>>,
}

impl Buffer {
    fn new(header: &ChunkHeader, now: i64) -> Self {
        Self {
            hash: header.hash.clone(),
            version: header.version.clone(),
            chunks: vec![None; header.count as usize],
            size: 0,
            started_ms: now,
            complete: None,
        }
    }

    /// The joined bytes, when they are an avatar with the hash the chunks named.
    fn joined(&self) -> Result<Vec<u8>, DocumentError> {
        let bytes = join_chunks(self.chunks.iter().flatten().map(Vec::as_slice));
        if inspect_avatar(&bytes)?.hash != self.hash {
            return Err(DocumentError::Avatar(AvatarProblem::HashMismatch));
        }
        Ok(bytes)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Assembly {
    open: HashMap<UserId, Buffer>,
}

impl Assembly {
    /// Throws away what was started more than 10 minutes ago.
    pub(crate) fn sweep(&mut self, now: i64) {
        self.open
            .retain(|_, buffer| now.saturating_sub(buffer.started_ms) <= ASSEMBLY_TTL_MS);
    }

    pub(crate) fn remove(&mut self, user: &UserId) {
        self.open.remove(user);
    }

    fn make_room(&mut self) {
        if self.open.len() < MAX_OPEN {
            return;
        }
        let oldest = self.open.iter().min_by_key(|(_, b)| b.started_ms);
        if let Some(user) = oldest.map(|(user, _)| user.clone()) {
            self.open.remove(&user);
        }
    }

    /// Takes one chunk; its header was checked. A chunk of another hash replaces the buffer
    /// unless it is older; a count that disagrees drops it; a repeat is ignored. When the
    /// last chunk arrives the bytes are checked and kept.
    pub(crate) fn add(
        &mut self,
        user: &UserId,
        header: &ChunkHeader,
        raw: &[u8],
        now: i64,
    ) -> Result<(), DocumentError> {
        self.sweep(now);
        if let Some(held) = self.open.get(user) {
            if held.hash != header.hash {
                if header.version < held.version {
                    return Ok(());
                }
                self.open.remove(user);
            } else if held.complete.is_some() {
                return Ok(());
            } else if held.chunks.len() != header.count as usize {
                self.open.remove(user);
                return Ok(());
            }
        }
        if !self.open.contains_key(user) {
            self.make_room();
        }
        let buffer = self
            .open
            .entry(user.clone())
            .or_insert_with(|| Buffer::new(header, now));
        let Some(slot) = buffer.chunks.get_mut(header.index as usize) else {
            return Ok(());
        };
        if slot.is_some() {
            return Ok(());
        }
        *slot = Some(raw.to_vec());
        buffer.size += raw.len();
        let over = buffer.size > AVATAR_MAX_BYTES;
        if !over && buffer.chunks.iter().any(Option::is_none) {
            return Ok(());
        }
        let joined = if over {
            Err(DocumentError::Avatar(AvatarProblem::TooLarge))
        } else {
            buffer.joined()
        };
        match joined {
            Ok(bytes) => {
                buffer.chunks.clear();
                buffer.complete = Some(bytes);
                Ok(())
            }
            Err(error) => {
                self.open.remove(user);
                Err(error)
            }
        }
    }

    /// The finished avatar of `user` named `hash`, if it is waiting.
    fn finished(&self, user: &UserId, hash: &str) -> Option<Vec<u8>> {
        let buffer = self.open.get(user).filter(|buffer| buffer.hash == hash)?;
        buffer.complete.clone()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.open.len()
    }
}

/// The hash the newest cached profile of `user` names.
fn named_hash(inner: &Inner, user: &UserId) -> Result<Option<String>, DocumentError> {
    let row = inner.store.document(user, "profile")?;
    Ok(row.and_then(|row| Some(row.doc.get("avatar")?.get("hash")?.as_str()?.to_owned())))
}

/// Stores the finished avatar `hash` of `user` when the profile names it.
fn finish(inner: &Inner, user: &UserId, hash: &str) -> Result<bool, DocumentError> {
    let now = inner.documents.now_ms();
    let finished = {
        let mut held = inner.documents.assembly();
        held.sweep(now);
        held.finished(user, hash)
    };
    let Some(bytes) = finished else {
        return Ok(false);
    };
    if named_hash(inner, user)?.as_deref() != Some(hash) {
        return Ok(false);
    }
    BlobStore::in_data_dir(&inner.data_dir).put_bytes(&bytes)?;
    inner.store.set_peer_avatar(user, hash, now)?;
    inner.documents.assembly().remove(user);
    inner.publish(EngineEvent::FriendDocumentsChanged {
        user_id: user.clone(),
        kinds: vec!["avatar".to_owned()],
    });
    Ok(true)
}

/// Takes a verified chunk of a known user; true when it completed an avatar that was stored.
pub(super) fn take_chunk(
    inner: &Inner,
    user: &UserId,
    header: &ChunkHeader,
    raw: &[u8],
) -> Result<bool, DocumentError> {
    let held = inner.store.peer_avatar(user)?;
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    if held.is_some_and(|row| row.hash == header.hash && blobs.contains(&row.hash)) {
        // A hello sends the avatar again.
        return Ok(false);
    }
    let now = inner.documents.now_ms();
    inner.documents.assembly().add(user, header, raw, now)?;
    finish(inner, user, &header.hash)
}

/// A profile of `user` was stored: an avatar that waited for it is stored, and the row of one
/// it no longer names is dropped.
pub(super) fn profile_stored(inner: &Inner, user: &UserId) -> Result<(), DocumentError> {
    match named_hash(inner, user)? {
        Some(hash) => {
            finish(inner, user, &hash)?;
        }
        None => {
            inner.store.clear_peer_avatar(user)?;
        }
    }
    Ok(())
}
