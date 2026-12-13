//! Releases of a repository, and where they come from.

use std::fmt;
use std::io::Write;
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};

use crate::{ExtensionError, Result};

/// A repository, as `owner/repo`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RepoRef {
    owner: String,
    name: String,
}

impl RepoRef {
    /// Only `owner/repo`; not a URL.
    pub fn parse(text: &str) -> Result<Self> {
        let valid = |owner: &str, name: &str| {
            (1..=39).contains(&owner.len())
                && owner
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && (1..=100).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && name != "."
                && name != ".."
        };
        match text.split_once('/') {
            Some((owner, name)) if valid(owner, name) => Ok(Self {
                owner: owner.to_owned(),
                name: name.to_owned(),
            }),
            _ => Err(ExtensionError::InvalidRepo),
        }
    }
}

impl fmt::Display for RepoRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// An access token that is passed through and never kept. Its `Debug` hides it.
#[derive(Clone, PartialEq, Eq)]
pub struct ReleaseToken(String);

impl ReleaseToken {
    /// An empty one is none at all.
    pub fn parse(token: Option<String>) -> Result<Option<Self>> {
        match token {
            None => Ok(None),
            Some(token) if token.is_empty() => Ok(None),
            Some(token) if token.bytes().all(|b| b.is_ascii_graphic()) => Ok(Some(Self(token))),
            Some(_) => Err(ExtensionError::InvalidToken),
        }
    }

    /// The secret itself, for the request that needs it.
    pub fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ReleaseToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub draft: bool,
    pub prerelease: bool,
    /// The Unix epoch for a draft, which has none.
    pub published_at: DateTime<Utc>,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub size: u64,
    /// The asset's API address, for requests with a token.
    pub api_url: String,
    /// The address for requests without one.
    pub browser_url: String,
}

/// Where releases come from. Calls block.
pub trait ReleaseSource: fmt::Debug + Send + Sync {
    /// The newest releases of the repository.
    fn list(&self, repo: &RepoRef, token: Option<&ReleaseToken>) -> Result<Vec<Release>>;

    fn by_tag(&self, repo: &RepoRef, tag: &str, token: Option<&ReleaseToken>) -> Result<Release>;

    /// Writes the asset's bytes, exactly [`ReleaseAsset::size`] of them, stopping soon after
    /// `cancel` is set.
    fn download(
        &self,
        asset: &ReleaseAsset,
        token: Option<&ReleaseToken>,
        writer: &mut dyn Write,
        cancel: &AtomicBool,
    ) -> Result<()>;
}

#[cfg(test)]
#[path = "release_tests.rs"]
pub(crate) mod tests;
