//! Where an installed extension came from.

use serde::{Deserialize, Serialize};

/// How an extension got installed. Core gives no source special standing beyond the rules
/// documented for `Bundled` (installed on open, can't be uninstalled).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExtensionSource {
    /// From the folder of zips the host ships (`EngineConfig.bundled_extensions_dir`).
    Bundled,
    /// From a GitHub release.
    Github,
    /// From a package zip.
    File,
    /// From an unpacked package folder, or a package put into an extension root by hand.
    Folder,
}
