//! What a host decides about an engine.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::KdfParams;
use lapis_extensions::{
    GitHubReleases, KeyringSecretStore, OsRunner, ReleaseSource, SecretStore, SidecarConfig,
    SidecarRunner,
};
use lapis_launch::{ProcessRunner, TokioRunner};
use lapis_saves::HostEnv;
use lapis_transfers::{AcquisitionProvider, TransferConfig};

use crate::probe::{Clock, HttpManifest, HttpWiki, ManifestFetcher, SystemClock, WikiClient};

/// How to open a [`crate::LapisEngine`]. [`EngineConfig::new`] fills in the defaults.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Holds `records.db`, the lock and everything else the engine keeps.
    pub data_dir: PathBuf,
    /// Extension folders in priority order; empty means `<data_dir>/extensions`.
    pub extension_roots: Vec<PathBuf>,
    /// A folder of extension zips the host ships. On open each one for this platform is
    /// installed (`source: bundled`, enabled when new) unless the same or a newer version
    /// already is. `None` installs nothing.
    pub bundled_extensions_dir: Option<PathBuf>,
    /// `None` uses the one kept in the data folder, made on first use.
    pub device_id: Option<String>,
    /// `None` reads this process's environment.
    pub host: Option<HostEnv>,
    pub transfer: TransferConfig,
    /// For launch scripts without their own.
    pub hook_timeout: Duration,
    /// How often games an earlier engine started are checked on.
    pub orphan_poll: Duration,
    /// Whether running games can reach the engine over the local IPC.
    pub ipc: bool,
    /// How long after a game asks for its saves to be recorded they are.
    pub flush_delay: Duration,
    /// How often a running game's achievement files are checked; kept within 10 ms to 2 s.
    pub achievement_poll: Duration,
    pub sidecar: SidecarConfig,
    /// Built-in providers; they keep their keys over extensions.
    pub providers: Vec<Arc<dyn AcquisitionProvider>>,
    pub process_runner: Arc<dyn ProcessRunner>,
    /// Runs the executable processor's tools; `None` uses `process_runner`.
    pub tool_runner: Option<Arc<dyn ProcessRunner>>,
    pub sidecar_runner: Arc<dyn SidecarRunner>,
    /// Where extensions are installed and updated from.
    pub release_source: Arc<dyn ReleaseSource>,
    /// Where save-path suggestions come from.
    pub wiki: Arc<dyn WikiClient>,
    /// The Ludusavi save manifest: where it is and how often it is checked again.
    pub save_manifest: SaveManifestConfig,
    /// Downloads the save manifest.
    pub manifest_fetcher: Arc<dyn ManifestFetcher>,
    /// What time it is, for how old the cached manifest is.
    pub clock: Arc<dyn Clock>,
    /// Where extension secrets (`format: "secret"` config values) are kept: the OS keychain
    /// by default. Hosts and tests may replace it; nothing falls back to plaintext.
    pub secret_store: Arc<dyn SecretStore>,
    /// The Argon2id cost of the recovery kits this engine exports. The kit records the cost
    /// it was made with, so a kit made with any cost restores everywhere. Defaults to the
    /// contract's 64 MiB, 3 passes, 1 lane; a host has no reason to lower it, tests do.
    pub kit_kdf: KdfParams,
}

impl EngineConfig {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            extension_roots: Vec::new(),
            bundled_extensions_dir: None,
            device_id: None,
            host: None,
            transfer: TransferConfig::default(),
            hook_timeout: Duration::from_secs(60),
            orphan_poll: Duration::from_secs(2),
            ipc: true,
            flush_delay: Duration::from_secs(2),
            achievement_poll: Duration::from_secs(2),
            sidecar: SidecarConfig::default(),
            providers: Vec::new(),
            process_runner: Arc::new(TokioRunner),
            tool_runner: None,
            sidecar_runner: Arc::new(OsRunner),
            release_source: Arc::new(GitHubReleases::new()),
            wiki: Arc::new(HttpWiki::new()),
            save_manifest: SaveManifestConfig::default(),
            manifest_fetcher: Arc::new(HttpManifest::new()),
            clock: Arc::new(SystemClock),
            // Touches no keychain until a secret is read or written.
            secret_store: Arc::new(KeyringSecretStore),
            kit_kdf: KdfParams::CONTRACT,
        }
    }
}

/// The Ludusavi manifest, a save-path source beside PCGamingWiki. Kept in
/// `<data_dir>/cache/save-manifest` and checked again at most once per `max_age`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveManifestConfig {
    pub url: String,
    /// Canonical id namespaces whose key may be matched against the manifest's Steam ids
    /// (e.g. `["steam"]`). Empty by default: then games are matched by title only.
    pub id_namespaces: Vec<String>,
    pub max_age: Duration,
}

impl Default for SaveManifestConfig {
    fn default() -> Self {
        Self {
            url: "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml".to_owned(),
            id_namespaces: Vec::new(),
            max_age: Duration::from_secs(7 * 24 * 60 * 60),
        }
    }
}
