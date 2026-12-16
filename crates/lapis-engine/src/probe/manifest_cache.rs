//! The Ludusavi manifest kept in `<data_dir>/cache/save-manifest`: `index.jsonl` and
//! `meta.json { url, etag, checkedAt }`. Checked again once `max_age` has passed, with the
//! tag held, so an unchanged manifest is not downloaded again.

use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};
use lapis_domain::CanonicalId;
use serde::{Deserialize, Serialize};

use super::manifest_fetch::{Fetched, ManifestError, ManifestFetcher};
use super::manifest_index::{IndexEntry, build_index};
use super::manifest_lookup::lookup;
use crate::SaveManifestConfig;
use crate::probe_dto::MatchedBy;

const INDEX: &str = "index.jsonl";
const META: &str = "meta.json";
const DOWNLOAD: &str = "manifest.yaml.part";
const INDEX_PART: &str = "index.jsonl.part";

/// What time it is; tests use their own.
pub trait Clock: Send + Sync + Debug {
    fn now(&self) -> DateTime<Utc>;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    url: String,
    etag: Option<String>,
    checked_at: DateTime<Utc>,
}

/// The index to read, if there is one, and why it may be missing or old.
#[derive(Debug, Default)]
pub(crate) struct Freshness {
    pub index: Option<PathBuf>,
    pub warning: Option<&'static str>,
}

#[derive(Debug)]
pub(crate) struct SaveManifest {
    dir: PathBuf,
    config: SaveManifestConfig,
    fetcher: Arc<dyn ManifestFetcher>,
    clock: Arc<dyn Clock>,
    /// One refresh at a time.
    lock: Mutex<()>,
}

impl SaveManifest {
    pub(crate) fn new(
        data_dir: &Path,
        config: SaveManifestConfig,
        fetcher: Arc<dyn ManifestFetcher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            dir: data_dir.join("cache").join("save-manifest"),
            config,
            fetcher,
            clock,
            lock: Mutex::new(()),
        }
    }

    /// The entry for a game, and a warning when the manifest could not be refreshed.
    /// `canonical_id` is matched by id only when its namespace is in `id_namespaces`.
    pub(crate) fn find(
        &self,
        title: &str,
        canonical_id: Option<&CanonicalId>,
    ) -> (Option<(IndexEntry, MatchedBy)>, Option<&'static str>) {
        let fresh = self.ensure_fresh();
        let Some(index) = fresh.index else {
            return (None, fresh.warning);
        };
        let allowed = canonical_id.filter(|id| {
            let namespace = id.namespace();
            self.config.id_namespaces.iter().any(|n| n == namespace)
        });
        let store_id = allowed.and_then(|id| id.key().parse::<u64>().ok());
        match lookup(&index, title, store_id) {
            Ok(found) => (found, fresh.warning),
            Err(_) => (None, Some("saveManifest.unavailable")),
        }
    }

    /// Downloads the manifest when there is no index, the address changed or `max_age` has
    /// passed. A failure keeps the index held, if any, and says so.
    pub(crate) fn ensure_fresh(&self) -> Freshness {
        let _one = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let index = self.dir.join(INDEX);
        let held = index.is_file().then(|| index.clone());
        let meta = self
            .meta()
            .filter(|m| m.url == self.config.url && held.is_some());
        let now = self.clock.now();
        let max_age = TimeDelta::from_std(self.config.max_age).unwrap_or(TimeDelta::MAX);
        if let Some(meta) = &meta
            && now.signed_duration_since(meta.checked_at) < max_age
        {
            return Freshness {
                index: held,
                warning: None,
            };
        }
        let etag = meta.and_then(|m| m.etag);
        match self.refresh(etag.as_deref(), now) {
            Ok(()) => Freshness {
                index: Some(index),
                warning: None,
            },
            Err(error) => Freshness {
                index: held,
                warning: Some(error.code()),
            },
        }
    }

    fn refresh(&self, etag: Option<&str>, now: DateTime<Utc>) -> Result<(), ManifestError> {
        let io = |e: std::io::Error| ManifestError::Unavailable(format!("cache: {e}"));
        fs::create_dir_all(&self.dir).map_err(io)?;
        let download = self.dir.join(DOWNLOAD);
        let fetched = self.fetcher.fetch(&self.config.url, etag, &download);
        let etag = match fetched {
            Ok(Fetched::NotModified) if etag.is_some() => etag.map(str::to_owned),
            Ok(Fetched::NotModified) => {
                return Err(ManifestError::BadResponse(
                    "not modified, though no copy is held".to_owned(),
                ));
            }
            Ok(Fetched::Written { etag }) => {
                let part = self.dir.join(INDEX_PART);
                let built = build_index(&download, &part)
                    .and_then(|_| fs::rename(&part, self.dir.join(INDEX)).map_err(io));
                let _ = fs::remove_file(&part);
                let _ = fs::remove_file(&download);
                built?;
                etag
            }
            Err(error) => {
                let _ = fs::remove_file(&download);
                return Err(error);
            }
        };
        let meta = Meta {
            url: self.config.url.clone(),
            etag,
            checked_at: now,
        };
        let bytes =
            serde_json::to_vec(&meta).map_err(|e| ManifestError::BadResponse(e.to_string()))?;
        lapis_fs::write_atomic(&self.dir.join(META), &bytes)
            .map_err(|e| ManifestError::Unavailable(format!("cache: {e}")))
    }

    fn meta(&self) -> Option<Meta> {
        let bytes = fs::read(self.dir.join(META)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}
