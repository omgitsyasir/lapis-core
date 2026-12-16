//! Looking for newer releases of what was installed from one.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lapis_domain::ReleaseOrigin;

use crate::reconcile::same_id;
use crate::select::{Selector, tag_version};
use crate::{
    ExtensionError, ExtensionManager, Fetched, InstallRequest, Release, ReleaseSource,
    ReleaseToken, RepoRef, Result,
};

/// An extension that came from a release, as it is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateTarget {
    pub extension_id: String,
    pub installed_version: String,
    pub origin: ReleaseOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestRelease {
    pub tag: String,
    /// Whether updating would change anything.
    pub available: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateCheck {
    pub target: UpdateTarget,
    /// Shared, since one repository's failure is every one of its extensions'.
    pub latest: Result<LatestRelease, Arc<ExtensionError>>,
}

impl ExtensionManager {
    /// Every recorded extension that came from a release.
    pub fn update_targets(&self) -> Result<Vec<UpdateTarget>> {
        let records = self.list()?;
        let origins = self.store.extension_origins()?;
        Ok(records
            .into_iter()
            .filter_map(|record| {
                let (_, origin) = origins.iter().find(|(id, _)| same_id(id, &record.id))?;
                Some(UpdateTarget {
                    extension_id: record.id,
                    installed_version: record.version,
                    origin: origin.clone(),
                })
            })
            .collect())
    }

    /// The recorded extension `id`, which must have come from a release.
    pub fn update_target(&self, id: &str) -> Result<UpdateTarget> {
        let record = self.record(id)?;
        let Some(origin) = self.store.extension_origin(&record.id)? else {
            return Err(ExtensionError::NotFromRelease(record.id));
        };
        Ok(UpdateTarget {
            extension_id: record.id,
            installed_version: record.version,
            origin,
        })
    }

    /// Asks each repository once.
    pub fn check_updates(
        &self,
        source: &dyn ReleaseSource,
        targets: Vec<UpdateTarget>,
        token: Option<&ReleaseToken>,
    ) -> Vec<UpdateCheck> {
        let mut listed: HashMap<String, Result<Vec<Release>, Arc<ExtensionError>>> = HashMap::new();
        targets
            .into_iter()
            .map(|target| {
                let releases = listed
                    .entry(target.origin.repo.to_ascii_lowercase())
                    .or_insert_with(|| {
                        RepoRef::parse(&target.origin.repo)
                            .and_then(|repo| source.list(&repo, token))
                            .map_err(Arc::new)
                    });
                let latest = match releases {
                    Ok(releases) => self.latest(&target, releases).map_err(Arc::new),
                    Err(error) => Err(Arc::clone(error)),
                };
                UpdateCheck { target, latest }
            })
            .collect()
    }

    /// Downloads the newer release of `target`, or `None` when there is none.
    pub fn fetch_update(
        &self,
        source: &dyn ReleaseSource,
        target: &UpdateTarget,
        token: Option<ReleaseToken>,
        cancel: &AtomicBool,
    ) -> Result<Option<Fetched>> {
        let origin = &target.origin;
        let request = InstallRequest {
            repo: RepoRef::parse(&origin.repo)?,
            tag: None,
            tag_prefix: origin.tag_prefix.clone(),
            asset_pattern: origin.asset_pattern.clone(),
            token,
        };
        let releases = source.list(&request.repo, request.token.as_ref())?;
        let (release, asset) = self.selector_of(origin).select(&releases)?;
        if !is_update(target, release) {
            return Ok(None);
        }
        let fetched = self.download(source, &request, release, asset, cancel)?;
        if fetched.manifest.id != target.extension_id {
            return Err(ExtensionError::IdMismatch {
                expected: target.extension_id.clone(),
                found: fetched.manifest.id.clone(),
            });
        }
        Ok(Some(fetched))
    }

    fn selector_of<'a>(&self, origin: &'a ReleaseOrigin) -> Selector<'a> {
        Selector {
            tag: None,
            tag_prefix: origin.tag_prefix.as_deref(),
            asset_pattern: origin.asset_pattern.as_deref(),
            os: self.os,
        }
    }

    fn latest(&self, target: &UpdateTarget, releases: &[Release]) -> Result<LatestRelease> {
        let (release, _) = self.selector_of(&target.origin).select(releases)?;
        Ok(LatestRelease {
            tag: release.tag.clone(),
            available: is_update(target, release),
        })
    }
}

/// Newer than the release installed from, or what is on disk is no longer that release.
fn is_update(target: &UpdateTarget, best: &Release) -> bool {
    let origin = &target.origin;
    let prefix = origin.tag_prefix.as_deref();
    let newer = match (
        tag_version(&best.tag, prefix),
        tag_version(&origin.tag, prefix),
    ) {
        (Some(best), Some(installed)) => best > installed,
        _ => best.tag != origin.tag && best.published_at > origin.published_at,
    };
    newer || target.installed_version != origin.version
}

#[cfg(test)]
#[path = "updates_tests.rs"]
mod tests;
