//! Installing from a release. Fetching takes neither the store nor a lock, so it may be
//! abandoned at any point; committing holds the manager's scan lock and is all or nothing.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};
use lapis_domain::{ExtensionManifest, ExtensionSource, InstalledExtension, ReleaseOrigin};

use crate::reconcile::{same_id, source_key};
use crate::select::Selector;
use crate::unpack::{Staging, unpack};
use crate::{
    ExtensionError, ExtensionManager, Release, ReleaseAsset, ReleaseSource, ReleaseToken, RepoRef,
    Result,
};

pub(crate) const REPLACED: &str = ".replaced";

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
    /// Where it is being installed from.
    pub(crate) source: ExtensionSource,
    pub(crate) _staging: Staging,
}

impl Fetched {
    /// The id of the package, as its manifest spells it.
    pub fn extension_id(&self) -> &str {
        &self.manifest.id
    }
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
            source: ExtensionSource::Github,
            _staging: staging,
        })
    }

    /// Puts a fetched package in the place of any other version of it. A new install is never
    /// enabled, except a bundled one; an update keeps the player's choice.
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
        self.check_source(
            &id,
            (fetched.source, fetched.origin.as_ref()),
            (old.as_ref().map(|o| o.source), old_origin.as_ref()),
        )?;

        let enabled = match (fetched.source, old.as_ref()) {
            // The host chose to ship it, which is the consent; the player's choice is kept.
            (ExtensionSource::Bundled, old) => old.is_none_or(|o| o.enabled),
            (_, old) => old.is_some_and(|o| o.enabled),
        };
        let dest = root.join(&id).join(&manifest.version);
        let record = InstalledExtension {
            id: id.clone(),
            version: manifest.version.clone(),
            kind: manifest.kind,
            display_name: manifest.display_name.clone(),
            enabled,
            is_executable: manifest.is_executable(),
            folder: dest.to_string_lossy().into_owned(),
            source_key: source_key(fetched.origin.as_ref()),
            source: fetched.source,
            installed_at: old.as_ref().map_or(now, |o| o.installed_at),
            provides: manifest.provides.clone(),
            permissions: manifest.permissions.clone(),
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
