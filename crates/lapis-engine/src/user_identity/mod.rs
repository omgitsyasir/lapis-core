//! The user identity (`protocol/v1/lapis-identity.md`): a user key that lives only in the
//! keychain, and the certificate that names this device under it. One install is one identity;
//! getting it onto another device is deferred 0.6.0.
//!
//! Opening the engine creates nothing here and does not touch the keychain.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lapis_domain::{
    DiagnosticLevel, DiagnosticSource, IDENTITY_TRANSPORT_IDS_KEY, SettingKey, TransportId,
};
use lapis_extensions::SecretStore;
use lapis_store::Store;

use crate::engine::Inner;
use crate::probe::Clock;

pub(crate) mod api;
pub(crate) mod codes;
mod dto;
pub(crate) mod key_entry;
pub(crate) mod key_trust;
pub(crate) mod keys;
pub(crate) mod random;
pub(crate) mod rotation;
pub(crate) mod transport;
pub(crate) mod view;

pub(crate) use codes::IdentityError;
pub use dto::{IdentityState, IdentityStateKind};
use key_entry::DirSecrets;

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
#[path = "keys_tests.rs"]
mod keys_tests;
#[cfg(test)]
#[path = "private_datasets_tests.rs"]
mod private_datasets_tests;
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
#[path = "upgrade_security_tests.rs"]
mod upgrade_security_tests;
#[cfg(test)]
#[path = "view_tests.rs"]
mod view_tests;

/// What the identity needs to run. Opening one reads nothing.
pub(crate) struct UserIdentity {
    /// The keychain as this data directory sees it.
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) clock: Arc<dyn Clock>,
    /// Serializes create and the transport ids.
    pub(crate) lock: tokio::sync::Mutex<()>,
    /// The number of skipped ops the log last said so for.
    reported_skipped: AtomicUsize,
}

// By hand: nothing of the keychain's contents may ever appear in a log.
impl fmt::Debug for UserIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UserIdentity").finish_non_exhaustive()
    }
}

impl UserIdentity {
    pub(crate) fn new(
        keychain: &Arc<dyn SecretStore>,
        clock: &Arc<dyn Clock>,
        store: &Arc<Store>,
        device_id: &str,
    ) -> Self {
        let secrets = DirSecrets::new(
            Arc::clone(keychain),
            Arc::clone(store),
            device_id.to_owned(),
        );
        Self {
            secrets: Arc::new(secrets),
            clock: Arc::clone(clock),
            lock: tokio::sync::Mutex::new(()),
            reported_skipped: AtomicUsize::new(0),
        }
    }

    /// Unix milliseconds by the injected clock.
    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now().timestamp_millis()
    }

    /// True when `skipped` is news: more than nothing and not what was last reported.
    fn skipped_is_news(&self, skipped: usize) -> bool {
        self.reported_skipped.swap(skipped, Ordering::Relaxed) != skipped && skipped > 0
    }
}

fn transport_ids_key() -> SettingKey<Vec<TransportId>> {
    SettingKey::fixed(&IDENTITY_TRANSPORT_IDS_KEY)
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
