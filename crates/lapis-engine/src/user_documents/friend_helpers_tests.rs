//! A friend made of a key: it signs what a friend's device would send, for the tests of the
//! inbound side.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use lapis_domain::{
    ChunkHeader, Hlc, KIND_AVATAR_CHUNK, KIND_PROFILE, SignedEnvelope, UserId,
    encode_chunk_payload, encode_envelope, split_chunks,
};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::codes::DocumentError;
use super::fixtures_build::read;
use super::peers::{Peer, register_peer};
use super::receive::{Received, receive};
use crate::user_identity::keys::UserKey;
use crate::user_identity::test_support::{Dev, TestClock, unhex};
use crate::{EngineError, EngineEvent};

pub(super) struct Friend {
    pub(super) key: UserKey,
    pub(super) id: UserId,
    pub(super) clock: Arc<TestClock>,
    versions: AtomicU32,
}

/// An engine with a ready identity, on a clock the test moves.
pub(super) async fn reader() -> (Dev, Arc<TestClock>) {
    let clock = TestClock::new();
    let shared = Arc::clone(&clock);
    let dev = Dev::with(|config| config.clock = shared).await;
    dev.engine.create_identity().await.unwrap();
    (dev, clock)
}

pub(super) fn register(at: &Dev, id: &UserId, public: &[u8; 32]) {
    register_peer(&at.engine.shared(), id, public).unwrap();
}

pub(super) async fn deliver(
    at: &Dev,
    from: &UserId,
    bytes: &[u8],
) -> Result<Received, DocumentError> {
    let peer = Peer {
        user_id: Some(from.clone()),
        device_id: None,
    };
    receive(&at.engine.shared(), peer, bytes).await
}

pub(super) fn code(result: Result<Received, DocumentError>) -> (String, Value) {
    let error = EngineError::from(result.expect_err("refused"));
    (error.code.to_string(), error.data.unwrap_or(Value::Null))
}

pub(super) fn drain(events: &mut broadcast::Receiver<EngineEvent>) -> Vec<EngineEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

/// The PNG fixture, padded to `len` bytes (only its header is read).
pub(super) fn png(len: usize) -> Vec<u8> {
    let mut bytes = unhex(read("avatar-png")["png"]["hex"].as_str().unwrap());
    bytes.resize(len.max(bytes.len()), 0);
    bytes
}

pub(super) fn hash_of(bytes: &[u8]) -> String {
    lapis_domain::inspect_avatar(bytes).unwrap().hash
}

impl Friend {
    pub(super) fn new(clock: &Arc<TestClock>) -> Self {
        let key = UserKey::generate().unwrap();
        Self {
            id: key.user_id(),
            key,
            clock: Arc::clone(clock),
            versions: AtomicU32::new(0),
        }
    }

    /// A friend that `at` knows.
    pub(super) fn known(at: &Dev, clock: &Arc<TestClock>) -> Self {
        let friend = Self::new(clock);
        register(at, &friend.id, &friend.key.public());
        friend
    }

    pub(super) fn version(&self) -> String {
        let n = self.versions.fetch_add(1, Ordering::SeqCst);
        let wall = u64::try_from(self.clock.now_ms()).unwrap();
        Hlc::new(wall, n).to_string()
    }

    pub(super) fn sign(&self, kind: &str, payload: &[u8]) -> SignedEnvelope {
        self.key.sign_envelope(kind, payload).unwrap()
    }

    pub(super) fn wire(&self, kind: &str, payload: &[u8]) -> Vec<u8> {
        encode_envelope(&self.sign(kind, payload)).unwrap()
    }

    /// A document of `kind` with a fresh version and time, and `members` on top.
    pub(super) fn payload(&self, kind_members: Value) -> Value {
        let mut payload = json!({"version": self.version(), "issuedAtMs": self.clock.now_ms()});
        let target = payload.as_object_mut().unwrap();
        for (name, value) in kind_members.as_object().unwrap() {
            target.insert(name.clone(), value.clone());
        }
        payload
    }

    pub(super) fn doc(&self, kind: &str, members: Value) -> Vec<u8> {
        let payload = self.payload(members);
        self.wire(kind, &serde_json::to_vec(&payload).unwrap())
    }

    pub(super) fn profile(&self, name: &str) -> Vec<u8> {
        self.doc(KIND_PROFILE, json!({"displayName": name}))
    }

    pub(super) fn profile_with_avatar(&self, avatar: &[u8]) -> Vec<u8> {
        let named = json!({"hash": hash_of(avatar), "format": "png", "size": avatar.len()});
        self.doc(KIND_PROFILE, json!({"displayName": "Ada", "avatar": named}))
    }

    pub(super) fn chunk(&self, hash: &str, index: u32, count: u32, raw: &[u8]) -> Vec<u8> {
        let header = ChunkHeader {
            version: self.version(),
            issued_at_ms: self.clock.now_ms(),
            hash: hash.to_owned(),
            index,
            count,
        };
        let payload = encode_chunk_payload(&header, raw).unwrap();
        self.wire(KIND_AVATAR_CHUNK, &payload)
    }

    pub(super) fn chunks(&self, avatar: &[u8], hash: &str) -> Vec<Vec<u8>> {
        let pieces = split_chunks(avatar);
        let count = u32::try_from(pieces.len()).unwrap();
        (0..count)
            .zip(pieces)
            .map(|(index, raw)| self.chunk(hash, index, count, raw))
            .collect()
    }

    pub(super) async fn send(&self, at: &Dev, bytes: &[u8]) -> Result<Received, DocumentError> {
        deliver(at, &self.id, bytes).await
    }
}
