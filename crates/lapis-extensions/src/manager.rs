//! The extensions of one engine: reload, approve, trust and enable.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use lapis_domain::{
    ExtensionApproval, ExtensionLoadError, InstalledExtension, Os, TrustedPublisher,
};
use lapis_store::Store;

use crate::load::{self, Package};
use crate::reconcile::{Scan, Scanned, reconcile, same_id};
use crate::verify::{Verification, check_files, check_signature, parse_key, verify};
use crate::{ExtensionError, Result};

#[derive(Debug)]
pub struct ExtensionManager {
    pub(crate) store: Arc<Store>,
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) os: Os,
    /// `None` until the first reload. Holding it serialises every change.
    scan: Mutex<Option<Scan>>,
}

impl ExtensionManager {
    /// `roots` are the extension folders in priority order.
    pub fn new(store: Arc<Store>, roots: Vec<PathBuf>, os: Os) -> Self {
        Self {
            store,
            roots,
            os,
            scan: Mutex::new(None),
        }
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
            let verification = self.verdict(&package)?;
            packages.push(Scanned {
                package,
                verification,
            });
        }
        let scan = state.insert(Scan {
            at: now,
            packages,
            load_errors: found.errors,
        });
        self.persist(scan)
    }

    /// The recorded extensions, present or not.
    pub fn list(&self) -> Result<Vec<InstalledExtension>> {
        Ok(self.store.extensions()?)
    }

    /// Why packages failed to load or can't be used.
    pub fn errors(&self) -> Result<Vec<ExtensionLoadError>> {
        Ok(self.store.extension_errors()?)
    }

    /// Lets this exact build run once it is enabled. Never enables it.
    pub fn approve(&self, id: &str, version: &str, now: DateTime<Utc>) -> Result<()> {
        let mut state = self.lock();
        let package = state
            .as_ref()
            .and_then(|scan| scan.find(id))
            .map(|s| &s.package)
            .filter(|p| p.manifest.version == version)
            .ok_or_else(|| ExtensionError::NotFound(format!("{id}@{version}")))?;
        let manifest = &package.manifest;
        if !manifest.is_executable() {
            return Err(ExtensionError::NotExecutable(manifest.id.clone()));
        }

        let publishers = self.store.trusted_publishers()?;
        let signed = check_files(&package.folder, manifest)
            .and_then(|()| check_signature(manifest, &publishers))
            .map_err(|reason| ExtensionError::NotUsable {
                id: manifest.id.clone(),
                reason,
            })?;
        self.store.approve_extension(&ExtensionApproval {
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            digest: signed.digest,
            publisher_key: signed.publisher_key,
            approved_at: now,
        })?;
        self.reverify(state.as_mut())
    }

    pub fn revoke_approval(&self, id: &str, version: &str) -> Result<bool> {
        let mut state = self.lock();
        // Approvals are kept under the manifest's spelling of the id.
        let id = state
            .as_ref()
            .and_then(|scan| scan.find(id))
            .map_or_else(|| id.to_owned(), |s| s.package.manifest.id.clone());
        let revoked = self.store.revoke_extension_approval(&id, version)?;
        self.reverify(state.as_mut())?;
        Ok(revoked)
    }

    /// Adds or renames a publisher whose signatures count.
    pub fn trust_publisher(&self, publisher: &TrustedPublisher) -> Result<()> {
        let mut state = self.lock();
        if parse_key(&publisher.key).is_none() {
            return Err(ExtensionError::InvalidPublisherKey);
        }
        self.store.trust_publisher(publisher)?;
        self.reverify(state.as_mut())
    }

    pub fn untrust_publisher(&self, key: &str) -> Result<bool> {
        let mut state = self.lock();
        let removed = self.store.untrust_publisher(key)?;
        self.reverify(state.as_mut())?;
        Ok(removed)
    }

    /// Enabling verifies the package again and fails unless it is trusted. Disabling always
    /// works.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let mut state = self.lock();
        let mut record = self.record(id)?;
        if enabled {
            self.require_trusted(state.as_mut(), &record.id)?;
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
    pub(crate) fn require_trusted(&self, scan: Option<&mut Scan>, id: &str) -> Result<Package> {
        let not_usable = |reason: &str| ExtensionError::NotUsable {
            id: id.to_owned(),
            reason: reason.to_owned(),
        };
        let found = scan.and_then(|scan| scan.position(id).map(|index| (scan, index)));
        let Some((scan, index)) = found else {
            return Err(not_usable("its package was not found by the last reload"));
        };
        let verification = self.verdict(&scan.packages[index].package)?;
        scan.packages[index].verification = verification.clone();
        self.persist(scan)?;

        match verification.problem() {
            Some(reason) => Err(not_usable(reason)),
            None => Ok(scan.packages[index].package.clone()),
        }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Option<Scan>> {
        // The scan is replaced or updated a whole value at a time, so a panic leaves it usable.
        self.scan.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn verdict(&self, package: &Package) -> Result<Verification> {
        let manifest = &package.manifest;
        let publishers = self.store.trusted_publishers()?;
        let approval = self
            .store
            .extension_approval(&manifest.id, &manifest.version)?;
        Ok(verify(
            &package.folder,
            manifest,
            &publishers,
            approval.as_ref(),
        ))
    }

    /// After a trust decision. Before the first reload there is nothing to refresh.
    fn reverify(&self, scan: Option<&mut Scan>) -> Result<()> {
        let Some(scan) = scan else { return Ok(()) };
        for scanned in &mut scan.packages {
            scanned.verification = self.verdict(&scanned.package)?;
        }
        self.persist(scan)
    }

    fn persist(&self, scan: &Scan) -> Result<()> {
        let records = self.store.extensions()?;
        let origins = self.store.extension_origins()?;
        let (records, errors) = reconcile(scan, &records, &origins);
        Ok(self.store.apply_extension_scan(&records, &errors)?)
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
