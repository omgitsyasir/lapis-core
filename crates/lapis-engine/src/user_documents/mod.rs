//! The user's signed public documents (`protocol/v1/lapis-identity.md` §9 to §14; Since
//! 0.1.0-beta.11): the own profile, avatar and identity settings, which sync between the
//! user's devices as ops of the identity dataset, the key rotation, and what the engine
//! publishes. A document is read as the newest version that verifies and is never trusted
//! for being the newest op.
//!
//! Opening the engine creates nothing here and reads nothing.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use lapis_domain::{PresencePayload, SignedEnvelope, StatsPayload, UserId};
use tokio::task::JoinHandle;
use uuid::Uuid;

use self::avatar_assembly::Assembly;
use self::own_presence::OwnDevices;
use self::publisher::Marks;
use self::rate_limit::RateLimits;
use self::relay::Requests;
use self::reported::Reported;
use self::sink::{DocumentSink, NoSink};
use crate::probe::Clock;

mod avatar_api;
mod avatar_assembly;
pub(crate) mod codes;
mod dto;
#[cfg(test)]
mod fixtures_build;
mod friend_api;
mod friend_dto;
mod my_documents;
pub(crate) mod outbound;
mod own_presence;
mod own_profile;
pub(crate) mod peers;
mod presence_build;
mod profile_api;
pub(crate) mod publisher;
mod rate_limit;
pub(crate) mod receive;
mod receive_checks;
mod relay;
mod reported;
mod rotation_own;
mod rotation_seen;
mod settings_api;
pub(crate) mod signed_read;
pub(crate) mod sink;
mod stats_build;

pub(crate) use avatar_api::avatar_arrived;
pub use dto::{AvatarDto, MyDocuments, ProfileDto, ProfileInput};
pub use friend_dto::{FriendDocuments, FriendPresence, FriendProfile, FriendStats};
pub(crate) use own_profile::own_landed;
pub(crate) use rotation_own::{finish_rotation, finish_rotation_at_open};

#[cfg(test)]
#[path = "avatar_api_tests.rs"]
mod avatar_api_tests;
#[cfg(test)]
#[path = "fixtures_tests.rs"]
mod fixtures_tests;
#[cfg(test)]
#[path = "link_helpers_tests.rs"]
mod link_helpers_tests;
#[cfg(test)]
#[path = "link_tests.rs"]
mod link_tests;
#[cfg(test)]
#[path = "my_documents_stats_tests.rs"]
mod my_documents_stats_tests;
#[cfg(test)]
#[path = "my_documents_tests.rs"]
mod my_documents_tests;
#[cfg(test)]
#[path = "own_skew_tests.rs"]
mod own_skew_tests;
#[cfg(test)]
#[path = "profile_api_tests.rs"]
mod profile_api_tests;
#[cfg(test)]
#[path = "publish_rate_tests.rs"]
mod publish_rate_tests;
#[cfg(test)]
#[path = "publisher_tests.rs"]
mod publisher_tests;
#[cfg(test)]
#[path = "rotation_fork_tests.rs"]
mod rotation_fork_tests;
#[cfg(test)]
#[path = "rotation_own_tests.rs"]
mod rotation_own_tests;
#[cfg(test)]
#[path = "routing_tests.rs"]
mod routing_tests;
#[cfg(test)]
#[path = "settings_api_tests.rs"]
mod settings_api_tests;
#[cfg(test)]
#[path = "signed_kinds_cases_tests.rs"]
mod signed_kinds_cases_tests;
#[cfg(test)]
#[path = "signed_kinds_tests.rs"]
mod signed_kinds_tests;
#[cfg(test)]
#[path = "signed_read_tests.rs"]
mod signed_read_tests;

#[cfg(test)]
#[path = "avatar_assembly_tests.rs"]
mod avatar_assembly_tests;
#[cfg(test)]
#[path = "friend_helpers_tests.rs"]
mod friend_helpers_tests;
#[cfg(test)]
#[path = "own_landed_tests.rs"]
mod own_landed_tests;
#[cfg(test)]
#[path = "rate_limit_tests.rs"]
mod rate_limit_tests;
#[cfg(test)]
#[path = "receive_tests.rs"]
mod receive_tests;
#[cfg(test)]
#[path = "relay_tests.rs"]
mod relay_tests;
#[cfg(test)]
#[path = "rotation_seen_tests.rs"]
mod rotation_seen_tests;
#[cfg(test)]
#[path = "sentinel_tests.rs"]
mod sentinel_tests;

/// What this device published last, with the envelopes a hello or a new profile sends again;
/// written by the publisher.
#[derive(Debug, Default)]
struct Published {
    presence: Option<(PresencePayload, SignedEnvelope)>,
    stats: Option<(StatsPayload, SignedEnvelope)>,
}

/// The runtime of the documents. Holds no key and no document content in anything it prints.
pub(crate) struct Documents {
    clock: Arc<dyn Clock>,
    published: Mutex<Published>,
    reported: Mutex<Reported>,
    /// Where messages go; nowhere until a transport is attached.
    sink: RwLock<Arc<dyn DocumentSink>>,
    /// What the other own devices last said of themselves.
    own_devices: Mutex<OwnDevices>,
    /// When each live run was first seen, by game id, for `runStartedAtMs`.
    run_starts: Mutex<HashMap<Uuid, i64>>,
    /// What wakes the publisher.
    marks: Marks,
    /// How much each sender sent within the last minute.
    limits: Mutex<RateLimits>,
    /// Friends' avatars that are arriving.
    assembling: Mutex<Assembly>,
    /// The relay requests waiting for an answer.
    requests: Mutex<Requests>,
    /// The publisher task, kept to tell whether shutdown ended it.
    publisher: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for Documents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Documents").finish_non_exhaustive()
    }
}

impl Documents {
    pub(crate) fn new(clock: &Arc<dyn Clock>) -> Self {
        Self {
            clock: Arc::clone(clock),
            published: Mutex::new(Published::default()),
            reported: Mutex::new(Reported::default()),
            sink: RwLock::new(Arc::new(NoSink)),
            own_devices: Mutex::new(OwnDevices::default()),
            run_starts: Mutex::new(HashMap::new()),
            marks: Marks::default(),
            limits: Mutex::new(RateLimits::default()),
            assembling: Mutex::new(Assembly::default()),
            requests: Mutex::new(Requests::default()),
            publisher: Mutex::new(None),
        }
    }

    /// Installs the transport; P9-core-03 does it once the sidecar is up.
    #[allow(dead_code)] // P9-core-03 attaches the transport; the tests do now.
    pub(crate) fn attach_sink(&self, sink: Arc<dyn DocumentSink>) {
        *self.sink.write().unwrap_or_else(PoisonError::into_inner) = sink;
    }

    fn sink(&self) -> Arc<dyn DocumentSink> {
        let held = self.sink.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&held)
    }

    pub(crate) fn limits(&self) -> MutexGuard<'_, RateLimits> {
        self.limits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn assembly(&self) -> MutexGuard<'_, Assembly> {
        self.assembling
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn requests(&self) -> MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drops what is held in memory about a user who is gone or has another UserID now.
    fn forget_in_memory(&self, user: &UserId) {
        self.assembly().remove(user);
        self.requests().forget(user);
    }

    /// Unix milliseconds by the injected clock.
    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now().timestamp_millis()
    }

    /// The presence and the stats published last, if any.
    pub(crate) fn published(&self) -> (Option<PresencePayload>, Option<StatsPayload>) {
        let held = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let presence = held.presence.as_ref().map(|(payload, _)| payload.clone());
        (
            presence,
            held.stats.as_ref().map(|(payload, _)| payload.clone()),
        )
    }

    /// The signed presence and stats last published.
    pub(crate) fn published_envelopes(&self) -> Vec<SignedEnvelope> {
        let held = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let presence = held.presence.iter().map(|(_, envelope)| envelope.clone());
        let stats = held.stats.iter().map(|(_, envelope)| envelope.clone());
        presence.chain(stats).collect()
    }

    fn set_presence(&self, payload: PresencePayload, envelope: SignedEnvelope) {
        let mut held = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        held.presence = Some((payload, envelope));
    }

    fn set_stats(&self, payload: StatsPayload, envelope: SignedEnvelope) {
        let mut held = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        held.stats = Some((payload, envelope));
    }

    /// Whether the publisher task has ended; false when it never started.
    #[cfg(test)]
    pub(crate) fn publisher_finished(&self) -> bool {
        let held = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        held.as_ref().is_some_and(JoinHandle::is_finished)
    }
}
