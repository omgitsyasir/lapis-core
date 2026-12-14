//! `lapis-extension.json` v1 packages: discovery, trust, the capability registry, overlay
//! packs and sidecars.
//!
//! Packages can also be installed and updated from GitHub Releases, described in
//! `protocol/v1/lapis-extension-releases.md`.
//!
//! [`ExtensionManager`] calls block and never run an extension's code. [`SidecarHost`] and
//! [`ExtensionProviders`] are what run it: the host is async, while
//! [`ProviderSource::find`](lapis_transfers::ProviderSource::find) blocks like the manager.
//!
//! The package layout, signed bytes and trust rules are written down in
//! `protocol/v1/lapis-extension-signing.md`, and the wire protocol in
//! `protocol/v1/lapis-extension-sidecar.md`.

mod acquisition;
mod canonical;
mod companion;
mod describe;
mod error;
mod github;
mod host;
mod host_search;
mod host_version;
mod http;
mod install;
mod install_file;
mod lines;
mod load;
mod manager;
mod overlay;
mod process;
mod publish;
mod reconcile;
mod registry;
mod release;
mod search;
mod search_check;
mod select;
mod session;
mod target;
mod unpack;
mod updates;
mod verify;
mod version;
mod wire;
mod wire_lenient;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use acquisition::{ExtensionProviders, SidecarAcquisition};
pub use canonical::canonical_bytes;
pub use describe::{
    DescribeRequest, DescribedAchievement, DescribedDlc, DescribedImage, DescribedMedia,
    DescribedScreenshot, DescribedTrailer, Description,
};
pub use error::{ExtensionError, Result};
pub use github::GitHubReleases;
pub use host::{SidecarConfig, SidecarHost};
pub use install::{Fetched, InstallRequest};
pub use load::MANIFEST_NAME;
pub use manager::ExtensionManager;
pub use process::{
    ExitFuture, OsRunner, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
};
pub use publish::{check_archive, publisher_fingerprint};
pub use registry::{CapabilityConflict, CapabilityDescriptor, Registry};
pub use release::{Release, ReleaseAsset, ReleaseSource, ReleaseToken, RepoRef};
pub use search::{
    CandidateArtwork, DiscoverMode, DiscoverRequest, DiscoveredTag, Discovery, MAX_SEARCH_LIMIT,
    SearchCandidate, SearchRequest, TagGroup, TagKind,
};
pub use search_check::is_tag_id;
pub use target::SidecarTarget;
pub use updates::{LatestRelease, UpdateCheck, UpdateTarget};
pub use version::{LatestVersion, VersionRequest};
