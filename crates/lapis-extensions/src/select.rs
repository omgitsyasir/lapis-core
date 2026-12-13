//! Which release, and which of its assets, an install or update means.

use chrono::{DateTime, Utc};
use lapis_domain::{Os, glob_matches};
use semver::Version;

use crate::{ExtensionError, Release, ReleaseAsset, Result};

const DEFAULT_PATTERN: &str = "lapis-extension-{platform}.zip";

#[derive(Debug, Clone, Copy)]
pub(crate) struct Selector<'a> {
    /// The one release wanted, which may then be a prerelease.
    pub tag: Option<&'a str>,
    pub tag_prefix: Option<&'a str>,
    pub asset_pattern: Option<&'a str>,
    pub os: Os,
}

/// The semver of a tag after its prefix and an optional `v`.
pub(crate) fn tag_version(tag: &str, prefix: Option<&str>) -> Option<Version> {
    let rest = tag.strip_prefix(prefix.unwrap_or_default())?;
    Version::parse(rest.strip_prefix('v').unwrap_or(rest)).ok()
}

impl Selector<'_> {
    fn pattern(&self) -> String {
        let platform = match self.os {
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::Macos => "macos",
        };
        self.asset_pattern
            .unwrap_or(DEFAULT_PATTERN)
            .replace("{platform}", platform)
    }

    fn considers(&self, release: &Release) -> bool {
        let named = match self.tag {
            Some(tag) => release.tag == tag,
            None => !release.prerelease,
        };
        let prefixed = self
            .tag_prefix
            .is_none_or(|prefix| release.tag.starts_with(prefix));
        // Under a prefix, only versions tell its tags from those of a longer one.
        let versioned = self.tag.is_some()
            || self.tag_prefix.is_none()
            || tag_version(&release.tag, self.tag_prefix).is_some();
        !release.draft && named && prefixed && versioned
    }

    /// The best release that has a matching asset, and that asset. Semver tags rank above
    /// all others, which rank by publication.
    pub fn select<'r>(&self, releases: &'r [Release]) -> Result<(&'r Release, &'r ReleaseAsset)> {
        let pattern = self.pattern();
        let best = releases
            .iter()
            .filter(|r| self.considers(r))
            .map(|release| {
                let assets: Vec<_> = release
                    .assets
                    .iter()
                    .filter(|a| glob_matches(&pattern, &a.name, true))
                    .collect();
                (release, assets)
            })
            .filter(|(_, assets)| !assets.is_empty())
            .max_by_key(|(r, _)| -> (Option<Version>, DateTime<Utc>) {
                (tag_version(&r.tag, self.tag_prefix), r.published_at)
            });
        match best {
            None => Err(ExtensionError::AssetNotFound(pattern)),
            Some((release, assets)) => match assets[..] {
                [asset] => Ok((release, asset)),
                _ => Err(ExtensionError::AssetAmbiguous(release.tag.clone())),
            },
        }
    }
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
