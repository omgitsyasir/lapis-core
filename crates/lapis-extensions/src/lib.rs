//! `lapis-extension.json` v1 packages: discovery, trust, the capability registry, overlay
//! packs and sidecars.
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
mod describe;
mod error;
mod host;
mod lines;
mod load;
mod manager;
mod overlay;
mod process;
mod reconcile;
mod registry;
mod session;
mod target;
mod verify;
mod wire;
mod wire_lenient;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use acquisition::{ExtensionProviders, SidecarAcquisition};
pub use canonical::canonical_bytes;
pub use describe::{
    DescribeRequest, DescribedAchievement, DescribedDlc, DescribedImage, Description,
};
pub use error::{ExtensionError, Result};
pub use host::{SidecarConfig, SidecarHost};
pub use load::MANIFEST_NAME;
pub use manager::ExtensionManager;
pub use process::{
    ExitFuture, OsRunner, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
};
pub use registry::{CapabilityConflict, CapabilityDescriptor, Registry};
pub use target::SidecarTarget;
