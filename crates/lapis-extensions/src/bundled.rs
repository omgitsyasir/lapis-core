//! The packages a host ships beside itself: installed or updated on open, enabled when new.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::ExtensionSource;

use crate::load::version_order;
use crate::reconcile::same_id;
use crate::verify::Verification;
use crate::{ExtensionError, ExtensionManager, Fetched, Result};

/// What installing the bundled packages did, by extension id; failures by file name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BundledOutcome {
    pub installed: Vec<String>,
    pub updated: Vec<String>,
    /// File name and why.
    pub failed: Vec<(String, String)>,
}

/// What to do with one bundled package.
enum Plan {
    Install,
    Update,
    Skip,
}

impl ExtensionManager {
    /// Installs every `*.zip` directly in `dir`, by name, unless the same or a newer version
    /// of it is already installed from there. A package made for another platform is skipped
    /// without a word, so a host may ship every platform's. One installed from anywhere else
    /// is never replaced. Never fails as a whole: a missing `dir` installs nothing.
    pub fn install_bundled(&self, dir: &Path, now: DateTime<Utc>) -> BundledOutcome {
        let mut outcome = BundledOutcome::default();
        for archive in zips(dir) {
            let name = archive
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            match self.install_one(&archive, now) {
                Ok(Some((id, Plan::Install))) => outcome.installed.push(id),
                Ok(Some((id, Plan::Update))) => outcome.updated.push(id),
                Ok(Some((_, Plan::Skip)) | None) => {}
                Err(error) => outcome.failed.push((name, error.to_string())),
            }
        }
        outcome
    }

    /// `None` for a package of another platform.
    fn install_one(&self, archive: &Path, now: DateTime<Utc>) -> Result<Option<(String, Plan)>> {
        let mut fetched = match self.fetch_file(archive) {
            Ok(fetched) => fetched,
            Err(ExtensionError::WrongPlatform { .. }) => return Ok(None),
            Err(error) => return Err(error),
        };
        fetched.source = ExtensionSource::Bundled;
        let id = fetched.manifest.id.clone();
        let plan = self.plan(&fetched)?;
        if matches!(plan, Plan::Install | Plan::Update) {
            self.commit(fetched, now)?;
        }
        Ok(Some((id, plan)))
    }

    fn plan(&self, fetched: &Fetched) -> Result<Plan> {
        let manifest = &fetched.manifest;
        let state = self.lock();
        let Some(old) = self
            .store
            .extensions()?
            .into_iter()
            .find(|r| same_id(&r.id, &manifest.id))
        else {
            return Ok(Plan::Install);
        };
        if old.source != ExtensionSource::Bundled {
            return Err(ExtensionError::SourceConflict(manifest.id.clone()));
        }
        let sound = state
            .as_ref()
            .and_then(|scan| scan.find(&manifest.id))
            .filter(|s| s.verification == Verification::Sound);
        let newer = sound.is_none_or(|s| {
            let installed = version_order(&s.package.manifest.version);
            version_order(&manifest.version).cmp(&installed) == Ordering::Greater
        });
        Ok(if newer { Plan::Update } else { Plan::Skip })
    }
}

/// The `*.zip` files directly in `dir`, by name; none when it can't be read.
fn zips(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .collect();
    found.sort();
    found
}

#[cfg(test)]
#[path = "bundled_tests.rs"]
mod tests;
