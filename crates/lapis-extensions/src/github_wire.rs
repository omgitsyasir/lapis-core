//! The release JSON GitHub's REST API answers with, and how it becomes a [`Release`].

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::{Release, ReleaseAsset};

#[derive(Deserialize)]
pub(crate) struct WireRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<DateTime<Utc>>,
    #[serde(default)]
    assets: Vec<WireAsset>,
}

#[derive(Deserialize)]
struct WireAsset {
    name: String,
    size: u64,
    url: String,
    browser_download_url: String,
}

impl From<WireRelease> for Release {
    fn from(wire: WireRelease) -> Self {
        Self {
            tag: wire.tag_name,
            draft: wire.draft,
            prerelease: wire.prerelease,
            published_at: wire.published_at.unwrap_or(DateTime::UNIX_EPOCH),
            assets: wire
                .assets
                .into_iter()
                .map(|a| ReleaseAsset {
                    name: a.name,
                    size: a.size,
                    api_url: a.url,
                    browser_url: a.browser_download_url,
                })
                .collect(),
        }
    }
}
