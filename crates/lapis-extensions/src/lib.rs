//! `lapis-extension.json` v1 packages: discovery, trust, the capability registry and overlay
//! packs. Nothing here runs an extension's code. Every call blocks.
//!
//! The package layout, signed bytes and trust rules are written down in
//! `protocol/v1/lapis-extension-signing.md`.

mod canonical;
mod error;
mod load;
mod manager;
mod overlay;
mod reconcile;
mod registry;
mod verify;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use canonical::canonical_bytes;
pub use error::{ExtensionError, Result};
pub use load::MANIFEST_NAME;
pub use manager::ExtensionManager;
pub use registry::{CapabilityConflict, CapabilityDescriptor, Registry};
