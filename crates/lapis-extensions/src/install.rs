//! Installing from a release. Fetching takes neither the store nor a lock, so it may be
//! abandoned at any point; committing holds the manager's scan lock and is all or nothing.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};
use lapis_domain::{ApprovalState, ExtensionManifest, InstalledExtension, ReleaseOrigin};

use crate::reconcile::{same_id, source_key};
use crate::select::Selector;
use crate::unpack::{Staging, unpack};
use crate::{
    ExtensionError, ExtensionManager, Release, ReleaseAsset, ReleaseSource, ReleaseToken, RepoRef,
    Result,
};

const REPLACED: &str = ".replaced";

/// What to install. Without a `tag` the newest release that fits is taken.
#[derive(Debug, Clone)]
pub struct InstallRequest {
    pub repo: RepoRef,
    pub tag: Option<String>,
    pub tag_prefix: Option<String>,
    pub asset_pattern: Option<String>,
    pub token: Option<ReleaseToken>,
}

/// A downloaded and checked package, not yet installed. Dropping it removes it.
#[derive(Debug)]
pub struct Fetched {
    pub(crate) folder: PathBuf,
    pub(crate) manifest: ExtensionManifest,
    /// None for a file on disk.
    pub(crate) origin: Option<ReleaseOrigin>,
    pub(crate) _staging: Staging,
}

impl ExtensionManager {
    /// Downloads and checks a package. Nothing that is installed is read or changed.
    pub fn fetch(
        &self,
        source: &dyn ReleaseSource,
        request: &InstallRequest,
        cancel: &AtomicBool,
    ) -> Result<Fetched> {
        let selector = Selector {
            tag: request.tag.as_deref(),
            tag_prefix: request.tag_prefix.as_deref(),
            asset_pattern: request.asset_pattern.as_deref(),
            os: self.os,
        };
        let token = request.token.as_ref();
        let releases = match selector.tag {
            Some(tag) => vec![source.by_tag(&request.repo, tag, token)?],
            None => source.list(&request.repo, token)?,
        };
        let (release, asset) = selector.select(&releases)?;
        self.download(source, request, release, asset, cancel)
    }

    pub(crate) fn download(
        &self,
        source: &dyn ReleaseSource,
        request: &InstallRequest,
        release: &Release,
        asset: &ReleaseAsset,
        cancel: &AtomicBool,
    ) -> Result<Fetched> {
        let staging = Staging::new(self.install_root()?)?;
        let archive = staging.path().join("asset.zip");
        let mut file = File::create(&archive)?;
        source.download(asset, request.token.as_ref(), &mut file, cancel)?;
        drop(file);
        if cancel.load(Ordering::SeqCst) {
            return Err(ExtensionError::DownloadFailed("cancelled".into()));
        }
        let (folder, manifest) = unpack(File::open(&archive)?, &staging, self.os)?;
        let origin = ReleaseOrigin {
            repo: request.repo.to_string(),
            tag_prefix: request.tag_prefix.clone(),
            asset_pattern: request.asset_pattern.clone(),
            tag: release.tag.clone(),
            version: manifest.version.clone(),
            published_at: release.published_at,
        };
        Ok(Fetched {
            folder,
            manifest,
            origin: Some(origin),
            _staging: staging,
        })
    }

    /// Puts a fetched package in the place of any other version of it. The player's trust,
    /// approval and enabling are never given by this.
    pub fn commit(&self, fetched: Fetched, now: DateTime<Utc>) -> Result<InstalledExtension> {
        let mut state = self.lock();
        let manifest = &fetched.manifest;
        let id = manifest.id.clone();
        let root = self.install_root()?;
        let old = self
            .store
            .extensions()?
            .into_iter()
            .find(|r| same_id(&r.id, &id));
        let old_origin = self.store.extension_origin(&id)?;
        self.check_source(&id, fetched.origin.as_ref(), old_origin.as_ref())?;

        let executable = manifest.is_executable();
        let dest = root.join(&id).join(&manifest.version);
        let record = InstalledExtension {
            id: id.clone(),
            version: manifest.version.clone(),
            kind: manifest.kind,
            display_name: manifest.display_name.clone(),
            enabled: !executable && old.as_ref().is_some_and(|o| !o.is_executable && o.enabled),
            is_executable: executable,
            folder: dest.to_string_lossy().into_owned(),
            source_key: source_key(fetched.origin.as_ref()),
            publisher_key: manifest.publisher_key.clone(),
            installed_at: old.as_ref().map_or(now, |o| o.installed_at),
            provides: manifest.provides.clone(),
            permissions: manifest.permissions.clone(),
            approval: if executable {
                ApprovalState::Needed
            } else {
                ApprovalState::NotRequired
            },
            problem: None,
        };
        // Recorded first, so that a crash after the move can't leave it enabled.
        self.store
            .set_installed(&id, Some(&record), fetched.origin.as_ref())?;

        if swap(root, &id, &fetched.folder, &dest).is_err() {
            self.store
                .set_installed(&id, old.as_ref(), old_origin.as_ref())?;
            return Err(ExtensionError::InUse(id));
        }
        self.reload_locked(&mut state, now)?;
        self.record(&id)
    }

    /// Removes what downloads left behind. Only for before anything can be downloading.
    pub fn clean_incoming(&self) -> Result<()> {
        Ok(Staging::clear(self.install_root()?)?)
    }

    pub(crate) fn install_root(&self) -> Result<&Path> {
        match self.roots.first() {
            Some(root) => Ok(root),
            None => Err(io::Error::other("there is no extension folder").into()),
        }
    }

    /// An id already on disk may only be replaced from the repository (or the file) it came from.
    fn check_source(
        &self,
        id: &str,
        new: Option<&ReleaseOrigin>,
        old: Option<&ReleaseOrigin>,
    ) -> Result<()> {
        let same_source = match (new, old) {
            (Some(n), Some(o)) => o.repo.eq_ignore_ascii_case(&n.repo),
            (None, None) => true,
            _ => false,
        };
        for (index, root) in self.roots.iter().enumerate() {
            let entries = match fs::read_dir(root) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            for entry in entries {
                let name = entry?.file_name();
                let Some(name) = name.to_str().filter(|n| same_id(n, id)) else {
                    continue;
                };
                // A file may only replace what is in the first folder, where it would go.
                if !same_source || (new.is_none() && index != 0) {
                    return Err(ExtensionError::SourceConflict(id.to_owned()));
                }
                // The folder would keep its spelling, and the package would not load.
                if index == 0 && name != id {
                    return Err(ExtensionError::IdMismatch {
                        expected: name.to_owned(),
                        found: id.to_owned(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Moves every version folder of `id` to `.replaced` and the staged one in. On failure the
/// folders are as they were.
fn swap(root: &Path, id: &str, staged: &Path, dest: &Path) -> io::Result<()> {
    let folder = root.join(id);
    let fresh = !folder.exists();
    let mut versions = Vec::new();
    if !fresh {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if !hidden && !entry.file_type()?.is_file() {
                versions.push(entry.file_name());
            }
        }
    }
    let replaced = root.join(REPLACED).join(id);
    if !versions.is_empty() {
        match fs::remove_dir_all(&replaced) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => fs::create_dir_all(&replaced)?,
        }
    }
    fs::create_dir_all(&folder)?;

    let mut moved = Vec::new();
    let result = versions
        .iter()
        .try_for_each(|name| {
            fs::rename(folder.join(name), replaced.join(name))?;
            moved.push(name);
            Ok(())
        })
        .and_then(|()| fs::rename(staged, dest));
    if result.is_err() {
        for name in moved {
            // One that can't go back stays in `.replaced`, where it can be found.
            let _ = fs::rename(replaced.join(name), folder.join(name));
        }
        if fresh {
            let _ = fs::remove_dir(&folder);
        }
    }
    result
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
