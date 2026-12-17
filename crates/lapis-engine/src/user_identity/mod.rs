//! The user identity (`protocol/v1/lapis-identity.md`): a user key that lives only in the
//! keychain, the certificates that say which devices hold it, and the way a device gets it:
//! created, restored from a recovery kit or (with the join mailbox) granted by another device.
//!
//! Opening the engine creates nothing here and does not touch the keychain.

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lapis_domain::{
    DiagnosticLevel, DiagnosticSource, IDENTITY_REVOKED_KEY, IDENTITY_TRANSPORT_IDS_KEY, KdfParams,
    SettingKey, TransportId, UserId,
};
use lapis_extensions::SecretStore;
use lapis_store::Store;

use crate::engine::Inner;
use crate::probe::Clock;

pub(crate) mod api;
pub(crate) mod codes;
mod dto;
mod join_api;
mod join_check;
mod join_complete;
mod join_mailbox;
pub(crate) mod keys;
mod kit;
mod random;
pub(crate) mod reconcile;
pub(crate) mod rotation;
mod seal;
pub(crate) mod transport;
pub(crate) mod view;

pub(crate) use codes::IdentityError;
pub use dto::{IdentityState, IdentityStateKind, JoinRequestDto, JoinRequestInfo, RecoveryKitDto};
use join_check::JoinMemory;

#[cfg(test)]
#[path = "api_tests.rs"]
mod api_tests;
#[cfg(test)]
#[path = "codes_tests.rs"]
mod codes_tests;
#[cfg(test)]
#[path = "forged_ops_tests.rs"]
mod forged_ops_tests;
#[cfg(test)]
#[path = "join_api_tests.rs"]
mod join_api_tests;
#[cfg(test)]
#[path = "join_check_tests.rs"]
mod join_check_tests;
#[cfg(test)]
#[path = "join_complete_tests.rs"]
mod join_complete_tests;
#[cfg(test)]
#[path = "join_grant_tests.rs"]
mod join_grant_tests;
#[cfg(test)]
#[path = "join_keychain_tests.rs"]
mod join_keychain_tests;
#[cfg(test)]
#[path = "join_rules_tests.rs"]
mod join_rules_tests;
#[cfg(test)]
#[path = "keys_tests.rs"]
mod keys_tests;
#[cfg(test)]
#[path = "kit_real_params_tests.rs"]
mod kit_real_params_tests;
#[cfg(test)]
#[path = "kit_tests.rs"]
mod kit_tests;
#[cfg(test)]
#[path = "private_datasets_tests.rs"]
mod private_datasets_tests;
#[cfg(test)]
#[path = "reconcile_tests.rs"]
mod reconcile_tests;
#[cfg(test)]
#[path = "seal_tests.rs"]
mod seal_tests;
#[cfg(test)]
#[path = "sentinel_tests.rs"]
mod sentinel_tests;
#[cfg(test)]
#[path = "test_support.rs"]
pub(crate) mod test_support;
#[cfg(test)]
#[path = "transport_tests.rs"]
mod transport_tests;
#[cfg(test)]
#[path = "view_tests.rs"]
mod view_tests;

/// What the identity needs to run. Opening one reads nothing.
pub(crate) struct UserIdentity {
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) clock: Arc<dyn Clock>,
    /// The Argon2id cost of the kits this engine makes.
    pub(crate) kdf: KdfParams,
    /// Serializes create, restore, join and revoke, and what follows a merge.
    pub(crate) lock: tokio::sync::Mutex<()>,
    /// The devices with a live certificate when the host was last told.
    seen: Mutex<BTreeSet<String>>,
    /// The number of skipped ops the log last said so for.
    reported_skipped: AtomicUsize,
    /// The competing UserIDs the log was told of in this run.
    conflicting: Mutex<BTreeSet<UserId>>,
    /// What this device remembers of the join requests it answered.
    join: Mutex<JoinMemory>,
    /// The join requests the host was told about in this run.
    announced: Mutex<HashSet<String>>,
}

// By hand: nothing of the keychain's contents may ever appear in a log.
impl fmt::Debug for UserIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UserIdentity")
            .field("kdf", &self.kdf)
            .finish_non_exhaustive()
    }
}

impl UserIdentity {
    pub(crate) fn new(
        secrets: &Arc<dyn SecretStore>,
        clock: &Arc<dyn Clock>,
        kdf: KdfParams,
    ) -> Self {
        Self {
            secrets: Arc::clone(secrets),
            clock: Arc::clone(clock),
            kdf,
            lock: tokio::sync::Mutex::new(()),
            seen: Mutex::new(BTreeSet::new()),
            reported_skipped: AtomicUsize::new(0),
            conflicting: Mutex::new(BTreeSet::new()),
            join: Mutex::new(JoinMemory::default()),
            announced: Mutex::new(HashSet::new()),
        }
    }

    /// Unix milliseconds by the injected clock.
    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now().timestamp_millis()
    }

    /// Records the devices the host was told about; true when they changed.
    pub(crate) fn swap_seen(&self, devices: BTreeSet<String>) -> bool {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *seen, devices) != *seen
    }

    /// Runs `with` on the memory of answered join requests.
    pub(crate) fn with_join<T>(&self, with: impl FnOnce(&mut JoinMemory) -> T) -> T {
        with(&mut self.join.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Records that the host is told of a join request; false when it was told already.
    pub(crate) fn announce_once(&self, request_id: &str) -> bool {
        let mut told = self
            .announced
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        told.insert(request_id.to_owned())
    }

    /// True when `user_id` was not yet reported as a competing identity in this run.
    fn conflict_is_news(&self, user_id: &UserId) -> bool {
        let mut told = self
            .conflicting
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        told.insert(user_id.clone())
    }

    /// True when `skipped` is news: more than nothing and not what was last reported.
    fn skipped_is_news(&self, skipped: usize) -> bool {
        self.reported_skipped.swap(skipped, Ordering::Relaxed) != skipped && skipped > 0
    }
}

fn revoked_key() -> SettingKey<bool> {
    SettingKey::fixed(&IDENTITY_REVOKED_KEY)
}

fn transport_ids_key() -> SettingKey<Vec<TransportId>> {
    SettingKey::fixed(&IDENTITY_TRANSPORT_IDS_KEY)
}

/// Whether another device revoked this one's part of the identity.
pub(crate) fn is_revoked(store: &Store) -> Result<bool, codes::IdentityError> {
    Ok(store.setting(&revoked_key())?.unwrap_or(false))
}

/// Says once per change that ops were skipped for not verifying.
pub(crate) fn note_skipped(inner: &Inner, skipped: usize) {
    if inner.identity.skipped_is_news(skipped) {
        let message = format!("{skipped} identity ops were skipped: they do not verify");
        let entry = crate::diagnostics::entry(
            DiagnosticLevel::Warning,
            DiagnosticSource::Engine,
            codes::BAD_SIGNATURE,
            message,
            None,
        );
        inner.log.write(vec![entry]);
    }
}

/// Says once per competing identity and run that the user key was rotated two ways.
pub(crate) fn note_conflicts(inner: &Inner, conflicts: &BTreeSet<UserId>) {
    for user_id in conflicts {
        if inner.identity.conflict_is_news(user_id) {
            let message = "the user key was rotated to more than one new key: \
                           the user has to settle which identity to keep";
            let entry = crate::diagnostics::entry(
                DiagnosticLevel::Warning,
                DiagnosticSource::Engine,
                codes::ROTATION_CONFLICT,
                message.to_owned(),
                None,
            );
            inner.log.write(vec![entry]);
        }
    }
}
