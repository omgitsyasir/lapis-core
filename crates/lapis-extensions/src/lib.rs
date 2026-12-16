//! `lapis-extension.json` packages (schema v2; v1 still reads): discovery, integrity, the capability registry, overlay
//! packs and sidecars. An extension runs when it is enabled and its files are intact.
//!
//! Packages can also be installed and updated from GitHub Releases, described in
//! `protocol/v1/lapis-extension-releases.md`.
//!
//! [`ExtensionManager`] calls block and never run an extension's code. [`SidecarHost`] and
//! [`ExtensionProviders`] are what run it: the host is async, while
//! [`ProviderSource::find`](lapis_transfers::ProviderSource::find) blocks like the manager.
//!
//! The package layout and integrity rules are written down in
//! `protocol/v1/lapis-extension-package.md`, and the wire protocol in
//! `protocol/v1/lapis-extension-sidecar.md`.

mod acquisition;
mod bundled;
mod companion;
mod config;
mod config_file;
mod daemon;
mod daemon_channel;
mod daemon_error;
mod daemon_hooks;
mod daemon_info;
mod daemon_io;
mod daemon_request;
mod daemon_run;
mod daemon_state;
mod daemon_wire;
mod describe;
mod error;
mod game_settings;
mod github;
mod github_wire;
mod host;
mod host_data;
mod host_prepare;
mod host_presence;
mod host_search;
mod host_version;
mod http;
mod install;
mod install_file;
mod install_folder;
mod install_source;
mod lines;
mod load;
mod manager;
mod overlay;
mod overlay_arch;
mod prepare;
mod prepare_files;
mod prepare_target;
mod presence_wire;
mod process;
mod publish;
mod reconcile;
mod registry;
mod release;
mod remote_manifest;
mod remote_notes;
mod remote_secrets;
mod remote_wire;
mod running;
mod search;
mod search_check;
mod secret_keyring;
mod secret_store;
mod secrets;
mod select;
mod session;
mod target;
mod uninstall;
mod unpack;
mod updates;
mod verify;
mod version;
mod wire;
mod wire_lenient;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

#[cfg(test)]
#[path = "service_support_tests.rs"]
mod service_support;

#[cfg(test)]
#[path = "service_manifest_tests.rs"]
mod service_manifest_tests;

#[cfg(test)]
#[path = "service_fixture_tests.rs"]
mod service_fixture_tests;

#[cfg(test)]
#[path = "fixture_tests.rs"]
mod fixture_tests;

#[cfg(test)]
#[path = "remote_fixture_tests.rs"]
mod remote_fixture_tests;

#[cfg(test)]
#[path = "presence_fixture_tests.rs"]
mod presence_fixture_tests;

pub use acquisition::{ExtensionProviders, SidecarAcquisition};
pub use bundled::BundledOutcome;
pub use companion::CompanionStart;
pub use config::ExtensionConfig;
pub use config_file::{CONFIG_FILE, CONFIG_VARIABLE, ENGINE_FOLDER, config_file_path};
pub use daemon::{
    BoxFuture, DaemonHandle, DaemonHooks, DaemonKind, DaemonReason, InitParams, SidecarDaemon,
};
pub use daemon_channel::{CallError, ChannelEnd, DaemonChannel, LogFn, Notification, ProgressFn};
pub use daemon_info::DaemonInfo;
pub use daemon_request::SidecarRequest;
pub use daemon_state::DaemonState;
pub use daemon_wire::CallFailure;
pub use describe::{
    DescribeRequest, DescribedAchievement, DescribedDlc, DescribedImage, DescribedMedia,
    DescribedScreenshot, DescribedTrailer, Description,
};
pub use error::{ExtensionError, Result};
pub use github::GitHubReleases;
pub use host::DATA_FOLDER as EXTENSION_DATA_FOLDER;
pub use host::{SidecarConfig, SidecarHost};
pub use install::{Fetched, InstallRequest};
pub use load::MANIFEST_NAME;
pub use manager::ExtensionManager;
pub use prepare::{PREPARE_TIMEOUT, PrepareAchievement, PrepareDlc, PrepareRequest, PrepareStat};
pub use prepare_files::{MAX_PREPARED_BYTES, PreparedFile, collect_prepared};
pub use prepare_target::PreparePlan;
pub use presence_wire::PresenceTextRequest;
pub use process::{
    ExitFuture, OsRunner, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
};
pub use publish::check_archive;
pub use registry::{CapabilityConflict, CapabilityDescriptor, Registry};
pub use release::{Release, ReleaseAsset, ReleaseSource, ReleaseToken, RepoRef};
pub use remote_manifest::RemoteInfo;
pub use remote_notes::{Authorized, Note, Progress, read_note};
pub use remote_wire::{
    ConfigureParams, HOST_PARAMS_CHANGED, MAX_HAS_BLOBS, PulledOps, RESERVED_PARAMS, TestOutcome,
    UnlockParams, authorize_params, authorize_result, get_blob_params, get_blob_result,
    has_blobs_params, has_blobs_result, host_params_changed_params, initialize_params,
    initialize_params_for, initialize_result, pull_ops_params, pull_ops_result, push_ops_params,
    push_ops_result, put_blob_params, remote_params, status_result, test_result, time_limit,
};
pub use search::{
    CandidateArtwork, DiscoverMode, DiscoverRequest, DiscoveredTag, Discovery, MAX_SEARCH_LIMIT,
    SearchCandidate, SearchRequest, TagGroup, TagKind,
};
pub use search_check::is_tag_id;
pub use secret_keyring::KeyringSecretStore;
pub use secret_store::{MemorySecretStore, SecretStore, SecretStoreError};
pub use secrets::{ExtensionNotices, SECRET_STORE_UNAVAILABLE, SECRETS_VARIABLE};
pub use target::SidecarTarget;
pub use updates::{LatestRelease, UpdateCheck, UpdateTarget};
pub use version::{LatestVersion, VersionRequest};
