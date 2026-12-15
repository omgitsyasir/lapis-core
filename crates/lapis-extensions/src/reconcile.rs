//! Turning a scan of the folders into the records and load errors `records.db` should hold.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use lapis_domain::{ExtensionLoadError, ExtensionSource, InstalledExtension, ReleaseOrigin};

use crate::load::Package;
use crate::verify::{Problem, Verification};

const FOLDER_SOURCE: &str = "folder";

/// Where a record says its package came from.
pub(crate) fn source_key(origin: Option<&ReleaseOrigin>) -> String {
    origin.map_or_else(
        || FOLDER_SOURCE.to_owned(),
        |o| format!("github:{}", o.repo),
    )
}

#[derive(Debug)]
pub(crate) struct Scanned {
    pub package: Package,
    pub verification: Verification,
}

/// What the last reload found, with the latest verdict on each package.
#[derive(Debug)]
pub(crate) struct Scan {
    pub at: DateTime<Utc>,
    pub packages: Vec<Scanned>,
    pub load_errors: Vec<ExtensionLoadError>,
    /// Packages that didn't load although their id is known, with why.
    pub refused: Vec<(String, Problem)>,
}

impl Scan {
    pub fn position(&self, id: &str) -> Option<usize> {
        self.packages
            .iter()
            .position(|s| same_id(&s.package.manifest.id, id))
    }

    pub fn find(&self, id: &str) -> Option<&Scanned> {
        self.position(id).map(|index| &self.packages[index])
    }

    /// Why the package of `id` didn't load, when that is known.
    pub fn refusal(&self, id: &str) -> Option<&Problem> {
        self.refused
            .iter()
            .find(|(found, _)| same_id(found, id))
            .map(|(_, problem)| problem)
    }
}

pub(crate) fn same_id(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The records to upsert and every current load error, one per folder.
pub(crate) fn reconcile(
    scan: &Scan,
    existing: &[InstalledExtension],
    origins: &[(String, ReleaseOrigin)],
) -> (Vec<InstalledExtension>, Vec<ExtensionLoadError>) {
    let mut errors = Errors::default();
    for error in &scan.load_errors {
        errors.add(error.clone());
    }

    let mut records = Vec::new();
    for scanned in &scan.packages {
        let manifest = &scanned.package.manifest;
        let folder = scanned.package.folder.to_string_lossy().into_owned();
        if let Some(problem) = scanned.verification.problem() {
            errors.add(ExtensionLoadError {
                folder: folder.clone(),
                extension_id: Some(manifest.id.clone()),
                message: problem.reason(),
                recorded_at: scan.at,
            });
        }

        let old = existing.iter().find(|r| same_id(&r.id, &manifest.id));
        let executable = manifest.is_executable();
        // A broken data package gets no record yet, so it can still start enabled later.
        if old.is_none() && !executable && scanned.verification != Verification::Sound {
            continue;
        }
        let enabled = match old {
            None => !executable,
            // The player's choice was about a package that couldn't run code.
            Some(old) if executable && !old.is_executable => false,
            // Updates keep it: the player is not asked again.
            Some(old) => old.enabled,
        };

        let origin = origins
            .iter()
            .find(|(id, _)| same_id(id, &manifest.id))
            .map(|(_, origin)| origin);
        // A package with no record was put into a root by hand, unless a release is recorded.
        let source = old.map_or(
            match origin {
                Some(_) => ExtensionSource::Github,
                None => ExtensionSource::Folder,
            },
            |r| r.source,
        );

        records.push(InstalledExtension {
            id: old.map_or_else(|| manifest.id.clone(), |r| r.id.clone()),
            version: manifest.version.clone(),
            kind: manifest.kind,
            display_name: manifest.display_name.clone(),
            enabled,
            is_executable: executable,
            folder,
            source_key: source_key(origin),
            source,
            installed_at: old.map_or(scan.at, |r| r.installed_at),
            provides: manifest.provides.clone(),
            permissions: manifest.permissions.clone(),
            problem: scanned.verification.problem().map(Problem::reason),
        });
    }

    // What the scan didn't load can't be used, whatever was decided about it.
    for record in existing {
        if scan.find(&record.id).is_some() {
            continue;
        }
        let message = match errors.0.get(&record.folder) {
            Some(error) => error.message.clone(),
            None => {
                let message = if Path::new(&record.folder).is_dir() {
                    "the package is not in any extension folder"
                } else {
                    "the package folder is missing"
                };
                errors.add(ExtensionLoadError {
                    folder: record.folder.clone(),
                    extension_id: Some(record.id.clone()),
                    message: message.into(),
                    recorded_at: scan.at,
                });
                message.to_owned()
            }
        };
        records.push(InstalledExtension {
            problem: Some(message),
            ..record.clone()
        });
    }

    (records, errors.0.into_values().collect())
}

/// By folder, which is what the store keys them on.
#[derive(Default)]
struct Errors(BTreeMap<String, ExtensionLoadError>);

impl Errors {
    fn add(&mut self, error: ExtensionLoadError) {
        self.0
            .entry(error.folder.clone())
            .and_modify(|first| {
                first.message = format!("{}; {}", first.message, error.message);
            })
            .or_insert(error);
    }
}
