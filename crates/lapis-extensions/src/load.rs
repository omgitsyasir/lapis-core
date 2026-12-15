//! Finding packages: `{root}/{id}/{version}/lapis-extension.json`. A bad package becomes a
//! load error and never stops the others. Links are not followed.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::{CoreError, ExtensionLoadError, ExtensionManifest, Os};

use crate::verify::Problem;

/// The manifest's file name, at the root of a package folder.
pub const MANIFEST_NAME: &str = "lapis-extension.json";

pub(crate) const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 5000;
pub(crate) const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Package {
    pub manifest: ExtensionManifest,
    /// The version folder.
    pub folder: PathBuf,
}

#[derive(Debug)]
pub(crate) struct Discovery {
    /// At most one per id.
    pub packages: Vec<Package>,
    pub errors: Vec<ExtensionLoadError>,
    /// The packages that were refused although their id is known, with why.
    pub refused: Vec<(String, Problem)>,
    at: DateTime<Utc>,
}

/// Why a folder isn't a package, and the id if it got that far.
pub(crate) type Rejected = (Option<String>, Problem);

/// `roots` are in priority order; a missing one yields nothing.
pub(crate) fn discover(roots: &[PathBuf], os: Os, now: DateTime<Utc>) -> Discovery {
    let mut found = Discovery {
        packages: Vec::new(),
        errors: Vec::new(),
        refused: Vec::new(),
        at: now,
    };
    // Lowercased id to the folder that has it.
    let mut claimed: HashMap<String, PathBuf> = HashMap::new();

    for root in roots {
        for id_folder in found.subfolders(root) {
            let mut candidates = Vec::new();
            for folder in found.subfolders(&id_folder) {
                match load(&folder, os) {
                    Ok(package) => candidates.push(package),
                    Err((id, problem)) => {
                        if let Some(id) = &id {
                            found.refused.push((id.clone(), problem.clone()));
                        }
                        found.fail(&folder, id, problem.reason());
                    }
                }
            }
            let newest = candidates
                .into_iter()
                .max_by_key(|p| version_order(&p.manifest.version));
            let Some(package) = newest else { continue };

            let id = package.manifest.id.to_lowercase();
            match claimed.get(&id) {
                Some(first) => {
                    let message = format!("duplicate of the package in {}", first.display());
                    found.fail(&package.folder, Some(package.manifest.id), message);
                }
                None => {
                    claimed.insert(id, package.folder.clone());
                    found.packages.push(package);
                }
            }
        }
    }
    found
}

/// Semver order; anything else sorts below it, by its text.
pub(crate) fn version_order(version: &str) -> (Option<semver::Version>, String) {
    (semver::Version::parse(version).ok(), version.to_owned())
}

impl Discovery {
    fn fail(&mut self, folder: &Path, extension_id: Option<String>, message: impl Into<String>) {
        self.errors.push(ExtensionLoadError {
            folder: folder.to_string_lossy().into_owned(),
            extension_id,
            message: message.into(),
            recorded_at: self.at,
        });
    }

    /// The real folders in `parent`, sorted, without dot-prefixed ones.
    fn subfolders(&mut self, parent: &Path) -> Vec<PathBuf> {
        let listed =
            fs::read_dir(parent).and_then(|entries| entries.collect::<io::Result<Vec<_>>>());
        let entries = match listed {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(e) => {
                self.fail(parent, None, format!("can't be read: {e}"));
                return Vec::new();
            }
        };

        let mut folders = Vec::new();
        for entry in entries {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // Of the entry itself, so a link is seen as a link.
            match entry.file_type() {
                Ok(kind) if kind.is_symlink() => {
                    self.fail(&entry.path(), None, "links are not followed");
                }
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(_) => {}
                Err(e) => self.fail(&entry.path(), None, format!("can't be read: {e}")),
            }
        }
        folders.sort();
        folders
    }
}

pub(crate) fn load(folder: &Path, os: Os) -> Result<Package, Rejected> {
    let unknown = |problem: Problem| (None, problem);
    let other = |message: String| unknown(Problem::Other(message));
    if folder.to_str().is_none() {
        return Err(other("the folder name is not UTF-8".into()));
    }
    let bytes = read_manifest(&folder.join(MANIFEST_NAME)).map_err(unknown)?;
    let manifest = ExtensionManifest::from_json(&bytes).map_err(|e| match e {
        // A v1-only kind: said as it is, `unsupported kind '<Kind>'`.
        CoreError::UnsupportedKind(_) => other(e.to_string()),
        CoreError::InvalidManifest(reason) => other(format!("unreadable manifest: {reason}")),
        e => other(format!("unreadable manifest: {e}")),
    })?;

    match check(folder, &manifest, os) {
        Ok(()) => Ok(Package {
            manifest,
            folder: folder.to_path_buf(),
        }),
        Err(problem) => Err((Some(manifest.id), problem)),
    }
}

pub(crate) fn read_manifest(path: &Path) -> Result<Vec<u8>, Problem> {
    let unreadable = |e: io::Error| Problem::Other(format!("can't read {MANIFEST_NAME}: {e}"));
    if !fs::symlink_metadata(path).map_err(unreadable)?.is_file() {
        return Err(Problem::Other(format!(
            "{MANIFEST_NAME} is not a regular file"
        )));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(Problem::TooLarge(format!(
            "{MANIFEST_NAME} is larger than 4 MiB"
        )));
    }
    Ok(bytes)
}

fn check(folder: &Path, manifest: &ExtensionManifest, os: Os) -> Result<(), Problem> {
    manifest
        .validate()
        .map_err(|e| Problem::Other(e.to_string()))?;

    let named = |path: Option<&Path>, wanted: &str| {
        path.and_then(Path::file_name)
            .is_some_and(|name| name == wanted)
    };
    if !named(Some(folder), &manifest.version) || !named(folder.parent(), &manifest.id) {
        return Err(Problem::Other(format!(
            "the folders don't match {}/{}",
            manifest.id, manifest.version
        )));
    }

    check_platform(manifest, os)?;
    check_size(manifest)
}

/// The manifest names this platform, or none.
pub(crate) fn check_platform(manifest: &ExtensionManifest, os: Os) -> Result<(), Problem> {
    let platform = match os {
        Os::Windows => "windows",
        Os::Linux => "linux",
        Os::Macos => "macos",
    };
    let platforms = &manifest.platforms;
    if !platforms.is_empty() && !platforms.iter().any(|p| p.eq_ignore_ascii_case(platform)) {
        return Err(Problem::WrongPlatform(platform.to_owned()));
    }
    Ok(())
}

/// At most [`MAX_FILES`] files and [`MAX_TOTAL_BYTES`] in all, as listed.
pub(crate) fn check_size(manifest: &ExtensionManifest) -> Result<(), Problem> {
    let total = manifest
        .files
        .iter()
        .fold(0u64, |sum, file| sum.saturating_add(file.size));
    if manifest.files.len() > MAX_FILES || total > MAX_TOTAL_BYTES {
        return Err(Problem::TooLarge("more than 5000 files or 2 GiB".into()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod tests;
