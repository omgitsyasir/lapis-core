//! The extensions of one engine: reload and enable.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use chrono::{DateTime, Utc};
use lapis_domain::{ExtensionLoadError, InstalledExtension, Os};
use lapis_store::Store;

use crate::load::{self, Package};
use crate::reconcile::{Scan, Scanned, reconcile, same_id};
use crate::secret_store::NoSecretStore;
use crate::verify::{Verification, verify};
use crate::{ExtensionError, ExtensionNotices, Result, SecretStore};

#[derive(Debug)]
pub struct ExtensionManager {
    pub(crate) store: Arc<Store>,
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) os: Os,
    /// `None` until the first reload. Holding it serialises every change.
    scan: Mutex<Option<Scan>>,
    /// Where secrets are kept; refuses everything unless one is given.
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) notices: OnceLock<Arc<dyn ExtensionNotices>>,
    /// The ids (lower case) already warned about the keychain.
    pub(crate) warned: Mutex<BTreeSet<String>>,
}

impl ExtensionManager {
    /// `roots` are the extension folders in priority order.
    pub fn new(store: Arc<Store>, roots: Vec<PathBuf>, os: Os) -> Self {
        Self {
            store,
            roots,
            os,
            scan: Mutex::new(None),
            secrets: Arc::new(NoSecretStore),
            notices: OnceLock::new(),
            warned: Mutex::default(),
        }
    }

    /// Keeps secrets in `secrets`. Without it every secret is refused, never kept elsewhere.
    #[must_use]
    pub fn with_secret_store(mut self, secrets: Arc<dyn SecretStore>) -> Self {
        self.secrets = secrets;
        self
    }

    /// Where warnings go, such as a start without secrets. Only the first call counts;
    /// before it they are dropped.
    pub fn set_notices(&self, notices: Arc<dyn ExtensionNotices>) {
        // A second call is ignored.
        let _ = self.notices.set(notices);
    }

    /// Scans the folders, verifies every package and records the result.
    pub fn reload(&self, now: DateTime<Utc>) -> Result<()> {
        self.reload_locked(&mut self.lock(), now)
    }

    /// [`reload`](Self::reload) for a caller that already holds the scan lock.
    pub(crate) fn reload_locked(&self, state: &mut Option<Scan>, now: DateTime<Utc>) -> Result<()> {
        let found = load::discover(&self.roots, self.os, now);
        let mut packages = Vec::new();
        for package in found.packages {
            let verification = verdict(&package);
            packages.push(Scanned {
                package,
                verification,
            });
        }
        let scan = state.insert(Scan {
            at: now,
            packages,
            load_errors: found.errors,
            refused: found.refused,
        });
        self.persist(scan)
    }

    /// The extension folders in priority order.
    #[must_use]
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The recorded extensions, present or not.
    pub fn list(&self) -> Result<Vec<InstalledExtension>> {
        Ok(self.store.extensions()?)
    }

    /// Why packages failed to load or can't be used.
    pub fn errors(&self) -> Result<Vec<ExtensionLoadError>> {
        Ok(self.store.extension_errors()?)
    }

    /// Enabling verifies the package's integrity again and fails unless it is sound.
    /// Disabling always works.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let mut state = self.lock();
        let mut record = self.record(id)?;
        if enabled {
            self.require_sound(state.as_mut(), &record.id)?;
            // The check may have rewritten the record from the package.
            record = self.record(id)?;
        }
        record.enabled = enabled;
        Ok(self.store.save_extension(&record)?)
    }

    pub(crate) fn record(&self, id: &str) -> Result<InstalledExtension> {
        self.store
            .extensions()?
            .into_iter()
            .find(|r| same_id(&r.id, id))
            .ok_or_else(|| ExtensionError::NotFound(id.to_owned()))
    }

    /// Verifies one scanned package again, records the verdict and returns the package.
    pub(crate) fn require_sound(&self, scan: Option<&mut Scan>, id: &str) -> Result<Package> {
        let Some(scan) = scan else {
            return Err(not_found(id));
        };
        let Some(index) = scan.position(id) else {
            return Err(match scan.refusal(id) {
                Some(problem) => problem.clone().into_error(id),
                None => not_found(id),
            });
        };
        let verification = verdict(&scan.packages[index].package);
        scan.packages[index].verification = verification.clone();
        self.persist(scan)?;

        match verification {
            Verification::Refused(problem) => Err(problem.into_error(id)),
            Verification::Sound => Ok(scan.packages[index].package.clone()),
        }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Option<Scan>> {
        // The scan is replaced or updated a whole value at a time, so a panic leaves it usable.
        self.scan.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn persist(&self, scan: &Scan) -> Result<()> {
        let records = self.store.extensions()?;
        let origins = self.store.extension_origins()?;
        let (records, errors) = reconcile(scan, &records, &origins);
        Ok(self.store.apply_extension_scan(&records, &errors)?)
    }
}

fn verdict(package: &Package) -> Verification {
    verify(&package.folder, &package.manifest)
}

fn not_found(id: &str) -> ExtensionError {
    ExtensionError::NotUsable {
        id: id.to_owned(),
        reason: "its package was not found by the last reload".into(),
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
