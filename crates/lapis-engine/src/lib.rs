//! The Lapis engine behind one type. A host opens a [`LapisEngine`] on a data folder, calls
//! it, listens to its [`EngineEvent`]s and calls [`LapisEngine::shutdown`] before dropping it.
//!
//! Requests and results are serde types in camelCase, and every failure is an [`EngineError`]
//! with a stable code. What a host needs from the crates underneath is re-exported here.

mod config;
mod dto;
mod engine;
mod error;
mod events;
mod extensions;
mod forward;
mod launch;
mod library;
mod open;
mod report;
mod saves;
mod transfers;

#[cfg(test)]
#[path = "sidecar_support_tests.rs"]
mod test_sidecar;
#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use config::EngineConfig;
pub use dto::{
    CompatDto, EnqueueResult, LaunchRequestDto, LaunchResult, RestoreResult, SaveChange,
    SnapshotResult, TransferRequestDto,
};
pub use engine::LapisEngine;
pub use error::{EngineError, Result};
pub use events::{ConflictReason, EngineEvent};
pub use report::{
    CapabilityDto, ConflictDto, ExtensionsOverview, FailedCommit, FailedRecovery, LaunchRecovery,
    RegistryDto, StartupReport, TransferRecovery,
};

pub use lapis_domain::{
    CanonicalId, ConfigFileSwap, ConfigProfile, ConfigTarget, ConnectivityMode, ConnectivityState,
    DeliveredContent, ExtensionKind, ExtensionLoadError, GameCapabilities, GameEntity,
    GameMetadata, GameSource, GameSourceKind, GameState, InstalledExtension, LaunchAction, Os,
    Permission, PrefixTarget, SaveLineageEntry, TransferJob, TransferKind, TransferState, TreeHash,
    TrustedPublisher,
};
pub use lapis_extensions::{
    ExitFuture, OsRunner, SidecarConfig, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError,
    SpawnSpec,
};
pub use lapis_launch::{
    EmulatorTemplate, ExitSummary, Hook, LaunchNotice, ProcessFuture, ProcessRunner, ProcessSpec,
    RunningProcess, TokioRunner,
};
pub use lapis_saves::HostEnv;
pub use lapis_transfers::{
    AcquisitionContext, AcquisitionProvider, CancelSignal, Delivery, ProgressReporter,
    ProviderError, ProviderFuture, TransferConfig,
};
