//! The Lapis domain model. Everything here is pure: no filesystem, network, clock or process access.
//! Callers pass in "now", device ids and reachability.

mod artwork;
mod canonical_id;
mod capabilities;
mod config_profile;
mod connectivity;
mod error;
mod extension;
mod game;
mod launch;
mod metadata;
mod overlay;
mod platform;
mod playtime;
mod protection;
mod rom;
mod save_lineage;
mod save_path;
mod source;
mod state;
mod transfer;
mod transfer_state;

pub use artwork::{ArtworkImage, ArtworkKind, ArtworkSet};
pub use canonical_id::CanonicalId;
pub use capabilities::{CapabilityContext, GameCapabilities};
pub use config_profile::{ConfigFileSwap, ConfigProfile, ConfigTarget, select_profile};
pub use connectivity::{ConnectivityMode, ConnectivityState};
pub use error::CoreError;
pub use extension::{ExtensionFile, ExtensionKind, ExtensionManifest, InstalledExtension};
pub use game::GameEntity;
pub use launch::{GameScripts, LaunchAction, ScriptHook};
pub use metadata::{GameMetadata, MultiplayerMode};
pub use overlay::{OverlayFileChange, OverlayLayer, OverlaySafety, OverlayState};
pub use platform::{Os, Runtime};
pub use playtime::{DevicePlaytime, PlaySession, PlaytimeLedger};
pub use protection::ProtectionInfo;
pub use rom::RomEntry;
pub use save_lineage::SaveLineageEntry;
pub use save_path::{SavePathKind, SavePathRule};
pub use source::{GameSource, GameSourceKind};
pub use state::GameState;
pub use transfer::{TransferError, TransferJob, TransferKind, TransferStep};
pub use transfer_state::TransferState;
