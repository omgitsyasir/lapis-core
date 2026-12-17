//! The sync instances in memory and the processes that serve them
//! (`protocol/v1/lapis-sync.md` §6.2). What starts and stops them is in `remote_open.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use lapis_domain::{Dataset, RemoteEncryption, RemoteStatus};
use lapis_extensions::{CapabilityDescriptor, DaemonState, SidecarDaemon};
use lapis_store::RemoteRow;

use crate::engine::Inner;
use crate::extension_host_params::HostParams;
use crate::remote_codes::{CRASH_LOOP, DISABLED, NOT_RUNNING};
use crate::remote_events::NoteLimits;

/// One instance as the engine holds it.
#[derive(Debug)]
pub(crate) struct RemoteInstance {
    row: RwLock<RemoteRow>,
    status: RwLock<RemoteStatus>,
    blob_limit: AtomicU64,
    /// What the extension declares of encryption; read from its manifest.
    encryption: RwLock<RemoteEncryption>,
    /// The JSON pointers the sidecar blamed when it last refused this instance's config.
    invalid: Mutex<Option<Vec<String>>>,
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RemoteInstance {
    pub(crate) fn new(row: RemoteRow, blob_limit: u64) -> Self {
        Self {
            row: RwLock::new(row),
            status: RwLock::new(RemoteStatus::error(NOT_RUNNING, "not started yet")),
            blob_limit: AtomicU64::new(blob_limit),
            encryption: RwLock::new(RemoteEncryption::None),
            invalid: Mutex::new(None),
        }
    }

    pub(crate) fn row(&self) -> RemoteRow {
        read(&self.row).clone()
    }

    pub(crate) fn set_row(&self, row: RemoteRow) {
        *write(&self.row) = row;
    }

    pub(crate) fn remote_id(&self) -> String {
        read(&self.row).remote_id.clone()
    }

    /// The extension's id as recorded.
    pub(crate) fn extension(&self) -> String {
        read(&self.row).extension_id.clone()
    }

    pub(crate) fn name(&self) -> String {
        read(&self.row).name.clone()
    }

    pub(crate) fn encryption(&self) -> RemoteEncryption {
        *read(&self.encryption)
    }

    pub(crate) fn set_encryption(&self, encryption: RemoteEncryption) {
        *write(&self.encryption) = encryption;
    }

    /// Whether what goes to the instance is encrypted end to end: by its manifest, or, for a
    /// `perInstance` one, by what its latest status says.
    pub(crate) fn encrypted(&self) -> bool {
        match self.encryption() {
            RemoteEncryption::None => false,
            RemoteEncryption::EndToEnd => true,
            RemoteEncryption::PerInstance => {
                read(&self.status).encryption == Some(RemoteEncryption::EndToEnd)
            }
        }
    }

    /// Forgets what the latest status said of encryption: it was said of another config.
    pub(crate) fn forget_reported_encryption(&self) {
        write(&self.status).encryption = None;
    }

    /// What the instance carries: its chosen datasets, `joinMailbox` always (its secret part
    /// is sealed), and `identity` and `friends` only through end-to-end encryption or when the
    /// row opts in, which a `perInstance` instance ignores (`protocol/v1/lapis-sync.md` §6.8).
    /// In [`Dataset::ALL`] order.
    pub(crate) fn datasets(&self) -> Vec<Dataset> {
        let row = read(&self.row);
        let opted_in = self.encryption() != RemoteEncryption::PerInstance;
        let private = self.encrypted() || (opted_in && row.sync_private_datasets);
        Dataset::ALL
            .into_iter()
            // Deferred 0.6.0: the arms of the datasets that are not synced are not reached.
            .filter(|d| d.is_synced())
            .filter(|d| match d {
                Dataset::JoinMailbox => true,
                Dataset::Identity | Dataset::Friends => private,
                other => row.datasets.contains(other),
            })
            .collect()
    }

    /// What the sidecar last reported.
    pub(crate) fn status(&self) -> RemoteStatus {
        read(&self.status).clone()
    }

    pub(crate) fn set_status(&self, status: RemoteStatus) {
        *write(&self.status) = status;
    }

    pub(crate) fn blob_limit(&self) -> u64 {
        self.blob_limit.load(Ordering::Relaxed)
    }

    pub(crate) fn set_blob_limit(&self, limit: u64) {
        self.blob_limit.store(limit, Ordering::Relaxed);
    }

    pub(crate) fn set_invalid(&self, paths: Option<Vec<String>>) {
        *locked(&self.invalid) = paths;
    }

    pub(crate) fn take_invalid(&self) -> Option<Vec<String>> {
        locked(&self.invalid).take()
    }
}

/// The key of an extension in the maps: its id in lower case.
pub(crate) fn key(extension_id: &str) -> String {
    extension_id.to_lowercase()
}

#[derive(Debug, Default)]
pub(crate) struct Remotes {
    daemons: Mutex<HashMap<String, Arc<SidecarDaemon>>>,
    instances: RwLock<HashMap<String, Arc<RemoteInstance>>>,
    /// Why a `Failed` process is, where that has a code of its own.
    failures: Mutex<HashMap<String, &'static str>>,
    /// Extensions whose secrets could not be read, said once each.
    warned: Mutex<HashSet<String>>,
    pub host_params: HostParams,
    pub limits: NoteLimits,
    /// The queue of each extension's notifications, drained in order by one task.
    pub(crate) ordered:
        Mutex<HashMap<String, tokio::sync::mpsc::UnboundedSender<crate::remote_events::Job>>>,
    /// The secret values of each extension and its instances, kept for a few seconds so a
    /// chatty sidecar does not read the keychain on every line.
    pub(crate) secret_cache: Mutex<HashMap<String, (std::time::Instant, Vec<String>)>>,
}

impl Remotes {
    /// Drops the cached secret values of an extension: its secrets or an instance's changed.
    pub(crate) fn forget_secrets(&self, extension_id: &str) {
        locked(&self.secret_cache).remove(&key(extension_id));
    }

    pub(crate) fn daemon(&self, extension_id: &str) -> Option<Arc<SidecarDaemon>> {
        locked(&self.daemons).get(&key(extension_id)).cloned()
    }

    pub(crate) fn set_daemon(&self, extension_id: &str, daemon: Arc<SidecarDaemon>) {
        locked(&self.daemons).insert(key(extension_id), daemon);
    }

    /// Every process, by its extension's id in lower case.
    pub(crate) fn snapshot(&self) -> Vec<(String, Arc<SidecarDaemon>)> {
        let held = locked(&self.daemons);
        held.iter()
            .map(|(k, d)| (k.clone(), Arc::clone(d)))
            .collect()
    }

    pub(crate) fn take_daemon(&self, extension_id: &str) -> Option<Arc<SidecarDaemon>> {
        locked(&self.daemons).remove(&key(extension_id))
    }

    pub(crate) fn take_daemons(&self) -> Vec<Arc<SidecarDaemon>> {
        locked(&self.daemons)
            .drain()
            .map(|(_, daemon)| daemon)
            .collect()
    }

    pub(crate) fn instance(&self, remote_id: &str) -> Option<Arc<RemoteInstance>> {
        read(&self.instances).get(remote_id).cloned()
    }

    pub(crate) fn put_instance(&self, instance: Arc<RemoteInstance>) {
        write(&self.instances).insert(instance.remote_id(), instance);
    }

    pub(crate) fn drop_instance(&self, remote_id: &str) -> Option<Arc<RemoteInstance>> {
        write(&self.instances).remove(remote_id)
    }

    /// Every instance, oldest first.
    pub(crate) fn instances(&self) -> Vec<Arc<RemoteInstance>> {
        let mut all: Vec<_> = read(&self.instances).values().cloned().collect();
        all.sort_by_key(|i| (i.row().created_at, i.remote_id()));
        all
    }

    pub(crate) fn instances_of(&self, extension_id: &str) -> Vec<Arc<RemoteInstance>> {
        let wanted = key(extension_id);
        let mut found: Vec<_> = self.instances();
        found.retain(|i| key(&i.extension()) == wanted);
        found
    }

    pub(crate) fn set_failure(&self, extension_id: &str, code: Option<&'static str>) {
        let mut failures = locked(&self.failures);
        match code {
            Some(code) => failures.insert(key(extension_id), code),
            None => failures.remove(&key(extension_id)),
        };
    }

    /// Whether an instance of one of the `usable` extensions (the registry's `Remote`
    /// entries: enabled, sound, present now) carries `saves`.
    pub(crate) fn carries_saves(&self, usable: &[CapabilityDescriptor]) -> bool {
        let usable: HashSet<String> = usable.iter().map(|d| key(&d.extension_id)).collect();
        self.instances().iter().any(|i| {
            i.datasets().contains(&Dataset::Saves) && usable.contains(&key(&i.extension()))
        })
    }

    /// The code a `Failed` process failed with, when it has one of its own.
    pub(crate) fn failed_code(&self, extension_id: &str) -> Option<&'static str> {
        let daemon = self.daemon(extension_id)?;
        if daemon.state() != DaemonState::Failed {
            return None;
        }
        locked(&self.failures).get(&key(extension_id)).copied()
    }

    /// True the first time `extension_id` is named.
    pub(crate) fn first_warning(&self, extension_id: &str) -> bool {
        locked(&self.warned).insert(key(extension_id))
    }

    /// What an instance's status is now: the sidecar's own while its process is up, else why
    /// there is none. Memory only. Blocking.
    pub(crate) fn status_of(&self, inner: &Inner, instance: &RemoteInstance) -> RemoteStatus {
        let extension = instance.extension();
        match self.daemon(&extension).map(|daemon| daemon.state()) {
            Some(DaemonState::Running | DaemonState::Starting) => instance.status(),
            Some(DaemonState::Failed) => {
                let code = locked(&self.failures)
                    .get(&key(&extension))
                    .copied()
                    .unwrap_or(CRASH_LOOP);
                RemoteStatus::error(
                    code,
                    "the extension's process failed and is not started again",
                )
            }
            Some(DaemonState::Backoff) => {
                RemoteStatus::error(NOT_RUNNING, "the extension's process is waiting to restart")
            }
            Some(DaemonState::Stopped) | None => {
                let enabled = inner.manager.remote_info(&extension).map(|i| i.enabled);
                match enabled {
                    Ok(false) => RemoteStatus::error(DISABLED, "the extension is disabled"),
                    _ => RemoteStatus::error(NOT_RUNNING, "the extension's process is not running"),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "remote_per_instance_tests.rs"]
mod per_instance_tests;
#[cfg(test)]
#[path = "remote_start_over_tests.rs"]
mod start_over_tests;
