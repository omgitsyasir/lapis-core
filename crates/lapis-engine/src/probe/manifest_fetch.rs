//! Downloading the Ludusavi save manifest, behind a trait so tests stay offline. Only the
//! manifest's address (and the tag of the copy held) ever leaves the machine.

use std::fmt::Debug;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ureq::Agent;
use ureq::tls::TlsConfig;

use crate::EngineError;

/// The largest manifest written to disk.
const MAX_BODY: u64 = 128 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("the save manifest could not be downloaded: {0}")]
    Unavailable(String),
    #[error("the save manifest is not usable: {0}")]
    BadResponse(String),
}

impl ManifestError {
    /// The stable code, also used as a suggestion warning.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "saveManifest.unavailable",
            Self::BadResponse(_) => "saveManifest.badResponse",
        }
    }
}

impl From<ManifestError> for EngineError {
    fn from(error: ManifestError) -> Self {
        Self {
            code: error.code(),
            message: error.to_string(),
            notices: Vec::new(),
            data: None,
        }
    }
}

/// What a download did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    /// The copy held (named by the tag sent) is still current; nothing was written.
    NotModified,
    /// A new copy was written to the file asked for.
    Written { etag: Option<String> },
}

/// Downloads the manifest at `url` into the file `into`, streaming it, never holding the
/// whole body in memory. `etag` is the tag of the copy held, if any. Blocks.
pub trait ManifestFetcher: Send + Sync + Debug {
    fn fetch(&self, url: &str, etag: Option<&str>, into: &Path) -> Result<Fetched, ManifestError>;
}

/// The real [`ManifestFetcher`]: HTTPS only, at most 128 MiB.
#[derive(Debug)]
pub struct HttpManifest(Agent);

impl Default for HttpManifest {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpManifest {
    pub fn new() -> Self {
        // Built with no provider of its own, ureq panics without one.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = TlsConfig::builder()
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(RESPONSE_TIMEOUT))
            .user_agent("lapis-engine")
            .build();
        Self(config.new_agent())
    }
}

impl ManifestFetcher for HttpManifest {
    fn fetch(&self, url: &str, etag: Option<&str>, into: &Path) -> Result<Fetched, ManifestError> {
        let mut request = self.0.get(url);
        if let Some(etag) = etag {
            request = request.header("If-None-Match", etag);
        }
        // ureq's errors can quote the address, so only a fixed text goes on.
        let response = request
            .call()
            .map_err(|_| ManifestError::Unavailable("the request failed".to_owned()))?;
        match response.status().as_u16() {
            304 => return Ok(Fetched::NotModified),
            200 => {}
            status => {
                return Err(ManifestError::Unavailable(format!("HTTP status {status}")));
            }
        }
        let etag = response
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        write_capped(response.into_body().into_reader(), into)?;
        Ok(Fetched::Written { etag })
    }
}

/// Copies `reader` into `into`, refusing more than [`MAX_BODY`] bytes.
fn write_capped(reader: impl Read, into: &Path) -> Result<(), ManifestError> {
    let failed = |_| ManifestError::Unavailable("the download was cut short".to_owned());
    let mut file = File::create(into)
        .map_err(|e| ManifestError::Unavailable(format!("the cache can't be written: {e}")))?;
    let written = io::copy(&mut reader.take(MAX_BODY + 1), &mut file).map_err(failed)?;
    if written > MAX_BODY {
        return Err(ManifestError::BadResponse("larger than 128 MiB".to_owned()));
    }
    Ok(())
}

/// Canned answers for tests: a manifest body with a tag, `304` when sent that tag (unless
/// told to always send the body), or a failure. Counts calls and records the tags sent.
#[derive(Debug, Default)]
pub struct FixtureManifest {
    state: Mutex<FixtureState>,
    calls: AtomicUsize,
}

#[derive(Debug, Default)]
struct FixtureState {
    body: Option<String>,
    etag: Option<String>,
    failing: bool,
    sent: Vec<Option<String>>,
}

impl FixtureManifest {
    /// Serves `yaml` with the tag `etag`.
    pub fn new(yaml: impl Into<String>, etag: impl Into<String>) -> Self {
        let fixture = Self::default();
        fixture.set_body(yaml, etag);
        fixture
    }

    /// Fails every download with `saveManifest.unavailable`.
    pub fn unavailable() -> Self {
        let fixture = Self::default();
        fixture.set_failing(true);
        fixture
    }

    fn state(&self) -> std::sync::MutexGuard<'_, FixtureState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Serves a new body under a new tag from now on.
    pub fn set_body(&self, yaml: impl Into<String>, etag: impl Into<String>) {
        let mut state = self.state();
        state.body = Some(yaml.into());
        state.etag = Some(etag.into());
    }

    pub fn set_failing(&self, failing: bool) {
        self.state().failing = failing;
    }

    /// How many downloads were asked for.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The tag sent with each download, in order.
    pub fn etags_sent(&self) -> Vec<Option<String>> {
        self.state().sent.clone()
    }
}

impl ManifestFetcher for FixtureManifest {
    fn fetch(&self, _url: &str, etag: Option<&str>, into: &Path) -> Result<Fetched, ManifestError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut state = self.state();
        state.sent.push(etag.map(str::to_owned));
        let Some(body) = state.body.clone().filter(|_| !state.failing) else {
            return Err(ManifestError::Unavailable("offline".to_owned()));
        };
        if etag.is_some() && etag == state.etag.as_deref() {
            return Ok(Fetched::NotModified);
        }
        write_capped(body.as_bytes(), into)?;
        Ok(Fetched::Written {
            etag: state.etag.clone(),
        })
    }
}
