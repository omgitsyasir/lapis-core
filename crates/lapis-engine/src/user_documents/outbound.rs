//! What leaves the engine: an envelope as wire bytes within the size caps, and what a friend
//! is sent of this user (`protocol/v1/lapis-identity.md` §8, §12, §13.1). A message over a cap
//! is never handed to the sink. Since 0.1.0-beta.11.

use lapis_domain::{
    ChunkHeader, KIND_AVATAR_CHUNK, MAX_WIRE_BYTES, SignedEnvelope, UserId, encode_chunk_payload,
    encode_envelope, encode_forward, split_chunks,
};
use lapis_fs::BlobStore;

use super::codes::DocumentError;
use super::own_profile::load_own;
use super::sink::{Audience, Outbound};
use crate::engine::Inner;
use crate::user_identity::IdentityError;
use crate::user_identity::view::IdentityView;

impl Outbound {
    /// The wire bytes of `envelope`: over 34 KiB is `document.tooLarge`.
    pub(crate) fn from_envelope(
        audience: Audience,
        envelope: &SignedEnvelope,
        ttl_seconds: Option<u32>,
    ) -> Result<Self, DocumentError> {
        Self::from_wire(audience, encode_envelope(envelope)?, ttl_seconds)
    }

    /// Complete wire bytes: over 46 KiB is `friends.tooLarge`.
    pub(crate) fn from_wire(
        audience: Audience,
        message: Vec<u8>,
        ttl_seconds: Option<u32>,
    ) -> Result<Self, DocumentError> {
        if message.len() > MAX_WIRE_BYTES {
            return Err(DocumentError::FriendsTooLarge);
        }
        Ok(Self {
            audience,
            message,
            ttl_seconds,
        })
    }

    /// The `forward` wrapper around `wire`, for an own device to deliver to `to`'s devices.
    #[allow(dead_code)] // P9-core-03 routes the messages that need it.
    pub(crate) fn forward(
        to: &UserId,
        wire: &[u8],
        ttl_seconds: Option<u32>,
    ) -> Result<Self, DocumentError> {
        Self::from_wire(Audience::OwnDevices, encode_forward(to, wire)?, ttl_seconds)
    }
}

impl super::Documents {
    /// Hands one message to the sink.
    pub(crate) fn send(&self, out: Outbound) {
        self.sink().send(out);
    }
}

/// The signed chunks of the avatar the own profile names, when its bytes are held here.
fn avatar_chunks(
    inner: &Inner,
    view: &IdentityView,
    hash: &str,
) -> Result<Vec<SignedEnvelope>, DocumentError> {
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    if !blobs.contains(hash) {
        return Ok(Vec::new());
    }
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let bytes = blobs.read_verified(hash)?;
    let pieces = split_chunks(&bytes);
    let version = inner.store.next_version()?.to_string();
    let now = inner.documents.now_ms();
    let count = u32::try_from(pieces.len()).unwrap_or(u32::MAX);
    let mut chunks = Vec::with_capacity(pieces.len());
    for (index, raw) in pieces.into_iter().enumerate() {
        let header = ChunkHeader {
            version: version.clone(),
            issued_at_ms: now,
            hash: hash.to_owned(),
            index: u32::try_from(index).unwrap_or(u32::MAX),
            count,
        };
        let payload = encode_chunk_payload(&header, raw)?;
        chunks.push(key.sign_envelope(KIND_AVATAR_CHUNK, &payload)?);
    }
    Ok(chunks)
}

/// The newest profile, then the chunks of its avatar (so an in-order link has the hash before
/// the chunks; a receiver takes either order). Nothing for a profile that was never set.
fn profile_messages(inner: &Inner, view: &IdentityView) -> Result<Vec<Outbound>, DocumentError> {
    let now = inner.documents.now_ms();
    let mut out = Vec::new();
    if let Some((profile, envelope)) = load_own(&inner.store, view, now)? {
        out.push(Outbound::from_envelope(Audience::Friends, &envelope, None)?);
        if let Some(avatar) = &profile.avatar {
            for chunk in avatar_chunks(inner, view, &avatar.hash)? {
                out.push(Outbound::from_envelope(Audience::Friends, &chunk, None)?);
            }
        }
    }
    Ok(out)
}

/// Everything a friend is sent of this user: the statements of earlier key rotations, the
/// profile and its avatar, then the presence and the stats last published. A rotation and a
/// hello carry it; a changed profile is sent on its own ([`send_profile`]), because a friend
/// takes only a few documents a minute.
pub(crate) fn publication(
    inner: &Inner,
    view: &IdentityView,
) -> Result<Vec<Outbound>, DocumentError> {
    let mut out = Vec::new();
    for envelope in super::rotation_seen::own_rotations(inner, view)? {
        out.push(Outbound::from_envelope(Audience::Friends, &envelope, None)?);
    }
    out.extend(profile_messages(inner, view)?);
    for envelope in inner.documents.published_envelopes() {
        if envelope.user_id == view.user_id {
            out.push(Outbound::from_envelope(Audience::Friends, &envelope, None)?);
        }
    }
    Ok(out)
}

fn send_all(inner: &Inner, messages: Result<Vec<Outbound>, DocumentError>) {
    // A failure is left for the next publication: the document itself is written already.
    for message in messages.unwrap_or_default() {
        inner.documents.send(message);
    }
}

/// Sends the whole publication to the friends.
pub(crate) fn send_publication(inner: &Inner, view: &IdentityView) {
    send_all(inner, publication(inner, view));
}

/// Sends the profile and its avatar to the friends.
pub(crate) fn send_profile(inner: &Inner, view: &IdentityView) {
    send_all(inner, profile_messages(inner, view));
}

/// The publication as a hello carries it (P9-core-03): empty without a ready identity.
#[allow(dead_code)] // P9-core-03 sends it in a hello.
pub(crate) fn current_publication(inner: &Inner) -> Vec<Outbound> {
    let Ok(view) = crate::user_identity::api::require_ready(inner) else {
        return Vec::new();
    };
    publication(inner, &view).unwrap_or_default()
}

#[cfg(test)]
#[path = "outbound_tests.rs"]
mod outbound_tests;
