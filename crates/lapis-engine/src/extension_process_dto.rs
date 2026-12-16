//! The state of one long-lived process, as `extension_processes` lists it.

use lapis_domain::ExtensionKind;
use lapis_extensions::DaemonState;
use serde::Serialize;

/// One running, waiting or failed process of a `Remote` or `Service` extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionProcessDto {
    /// The extension's id as recorded.
    pub id: String,
    /// `Remote` or `Service`.
    pub kind: ExtensionKind,
    pub state: DaemonState,
    /// The starts after the first.
    pub restarts: u32,
    /// Why, for `backoff` and `failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
