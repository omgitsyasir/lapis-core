//! The Lapis engine behind one type. A host opens a [`LapisEngine`] on a data folder, calls
//! it, listens to its [`EngineEvent`]s and calls [`LapisEngine::shutdown`] before dropping it.
//!
//! Requests and results are serde types in camelCase, and every failure is an [`EngineError`]
//! with a stable code. What a host needs from the crates underneath is re-exported here.

mod achievement_ingest;
mod achievement_ingest_read;
mod achievement_rules;
mod achievement_source_dto;
mod achievement_sources;
mod achievements;
mod blob_gc;
mod blob_open;
mod blocking_count;
mod call_codes;
mod call_rules;
mod companion;
mod config;
mod config_path_dto;
mod config_paths;
mod config_rules;
mod daemon_notify;
mod daemon_swap;
mod diagnostics;
mod dlc;
mod dto;
mod editing;
mod emulator_saves;
mod engine;
mod engine_close;
mod error;
mod events;
mod extension_call;
mod extension_call_remote;
mod extension_codes;
mod extension_config;
mod extension_host_params;
mod extension_notices;
mod extension_process_dto;
mod extension_processes;
mod extensions;
mod forward;
mod fs_codes;
mod game_settings;
mod host_language;
mod host_settings;
mod identity;
mod import;
mod install_dir;
mod installs;
mod ipc;
mod ipc_achievement;
mod ipc_attributes;
mod ipc_flush;
mod ipc_identity;
mod ipc_pump;
mod ipc_query;
mod ipc_runs;
mod ipc_snapshot;
mod ipc_stats;
mod ipc_sync;
mod ipc_sync_state;
mod launch;
mod library;
mod library_dto;
mod library_error;
mod media;
mod media_blobs;
mod notices;
mod open;
mod overlay_prepare;
mod overlay_prepare_params;
mod overlays;
mod playtime;
mod post_exit_sync;
mod presence_text;
mod presence_text_dto;
mod probe;
mod probe_dto;
mod processor;
mod redact;
mod refresh;
mod refresh_check;
mod refresh_hints;
mod refresh_media;
mod refresh_merge;
mod refresh_running;
mod refresh_wide;
mod remote_api;
mod remote_call;
mod remote_codes;
mod remote_config;
mod remote_ctx;
mod remote_dto;
mod remote_edit;
mod remote_events;
mod remote_open;
mod remote_registry;
mod remote_scrub;
mod remote_staging;
mod remote_start;
mod remote_transport;
mod report;
mod rule_pattern;
mod run_attributes;
mod saves;
mod scripts;
mod search;
mod search_dto;
mod service_feed;
mod service_feed_events;
mod service_feed_pump;
mod service_game;
mod service_hooks;
mod service_outbox;
mod service_requests;
mod services;
mod settings_codes;
mod stats;
mod storage;
mod storage_dto;
mod storage_media;
mod storage_walk;
mod store_identity;
mod sync_actions;
mod sync_api;
mod sync_backoff;
mod sync_blobs;
mod sync_change_watch;
mod sync_codes;
mod sync_conductor;
mod sync_conflicts;
mod sync_devices;
mod sync_dto;
mod sync_effects;
mod sync_effects_settings;
mod sync_fast_forward;
mod sync_initial;
mod sync_pass;
mod sync_push;
mod sync_save_dto;
mod sync_saves;
mod sync_scheduler;
mod sync_state;
mod sync_transport;
mod sync_work;
mod transfers;
mod uninstall;
mod user_details;
mod user_dto;
mod user_identity;
mod user_media;
mod version;
mod version_dto;
mod wide_anchor;

#[cfg(test)]
#[path = "extension_call_remote_tests.rs"]
mod extension_call_remote_tests;
#[cfg(test)]
#[path = "extension_call_tests.rs"]
mod extension_call_tests;
#[cfg(test)]
#[path = "host_params_language_tests.rs"]
mod host_params_language_tests;
#[cfg(test)]
#[path = "service_lifecycle_tests.rs"]
mod service_lifecycle_tests;
#[cfg(test)]
#[path = "service_processes_tests.rs"]
mod service_processes_tests;
#[cfg(test)]
#[path = "service_tests.rs"]
mod service_tests;
#[cfg(test)]
#[path = "settings_sync_tests.rs"]
mod settings_sync_tests;
#[cfg(test)]
#[path = "service_feed_support_tests.rs"]
mod test_feed;
#[cfg(test)]
#[path = "ipc_support_tests.rs"]
mod test_ipc;
#[cfg(test)]
#[path = "poll_support_tests.rs"]
mod test_poll;
#[cfg(test)]
#[path = "presence_support_tests.rs"]
mod test_presence;
#[cfg(test)]
#[path = "service_recorder_tests.rs"]
mod test_recorder;
#[cfg(test)]
#[path = "refresh_support_tests.rs"]
mod test_refresh;
#[cfg(test)]
#[path = "remote_support_tests.rs"]
mod test_remote;
#[cfg(test)]
#[path = "remote_store_tests.rs"]
mod test_remote_store;
#[cfg(test)]
#[path = "remote_sync_tests.rs"]
mod test_remote_sync;
#[cfg(test)]
#[path = "service_support_tests.rs"]
mod test_service;
#[cfg(test)]
#[path = "sidecar_support_tests.rs"]
mod test_sidecar;
#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;
#[cfg(test)]
#[path = "sync_support_tests.rs"]
mod test_sync;

pub use achievement_source_dto::{AchievementFormatDto, AchievementSourceTest, SourceTestError};
pub use config::{EngineConfig, SaveManifestConfig};
pub use config_path_dto::ConfigPathTest;
pub use dto::{
    CompatDto, EnqueueResult, LaunchRequestDto, LaunchResult, RefreshOptions, RefreshResult,
    RestoreResult, SaveChange, SnapshotResult, TransferRequestDto, UnlockResult,
};
pub use emulator_saves::EmulatorSaveDir;
pub use engine::LapisEngine;
pub use error::{EngineError, Result};
pub use events::{ConflictReason, EngineEvent};
pub use extension_process_dto::ExtensionProcessDto;
pub use installs::{ExtensionUpdate, InstallOptions, UpdateOptions};
pub use library_dto::{
    AchievementInput, AchievementReport, ArtworkInput, ArtworkRequest, DlcInput, LocalGameDto,
};
pub use presence_text_dto::{PresenceTableDto, PresenceTextDto};
pub use probe::{
    CargoQuery, Clock, Fetched, FixtureManifest, FixtureWiki, HttpManifest, HttpWiki,
    ManifestError, ManifestFetcher, SystemClock, WikiClient, WikiError,
};
pub use probe_dto::{
    ManifestSource, MatchedBy, ProbeTarget, SaveSuggestions, SuggestedKind, SuggestedRule,
    SuggestionProvider, WikiSource,
};
pub use processor::GameProcessorConfig;
pub use remote_dto::RemoteDto;
pub use report::{
    BundledFailure, BundledReport, CapabilityDto, ConflictDto, ExtensionConfigDto,
    ExtensionsOverview, FailedCommit, FailedRecovery, LaunchRecovery, RegistryDto, StartupReport,
    TransferRecovery,
};
pub use search_dto::{LibraryCandidate, SearchResult, TagCatalog};
pub use storage_dto::{StorageCategories, StorageCategory, StorageUsage};
pub use sync_dto::{
    ApplyReport, RemotePassReport, SyncEventError, SyncEventState, SyncPassReport, SyncStatusDto,
    SyncStatusState,
};
pub use sync_save_dto::{
    ConflictChoice, ConflictSide, ConflictSideKind, DeviceDto, PendingActionDto,
    PendingActionReason, ResolveResult, SaveNodeDto, SyncConflictDto,
};
pub use user_dto::{MediaOverrideInput, ScreenshotInput, TrailerInput, UserDetailsInput};
pub use user_identity::{
    IdentityState, IdentityStateKind, JoinRequestDto, JoinRequestInfo, RecoveryKitDto,
};
pub use version_dto::{InstalledVersionInput, PreUpdateSnapshot};

pub use lapis_domain::{
    Achievement, AchievementDefinition, AchievementProgress, AchievementRarity, AchievementSource,
    ActionKind, AgeRating, Arch, ArtworkImage, ArtworkKind, ArtworkSet, CanonicalId, ChangeBatch,
    Compatibility, CompatibilityLevel, CompletionStatus, ConfigFileSwap, ConfigProfile,
    ConfigTarget, ConnectivityMode, ConnectivityState, ControllerSupport, Dataset,
    DeliveredContent, DepotRef, Diagnostic, DiagnosticFilter, DiagnosticLevel, DiagnosticSource,
    DlcEntry, EffectiveDetails, EmulatorSaves, ExeCandidate, ExtensionKind, ExtensionLoadError,
    ExtensionSource, FeatureSource, GameCapabilities, GameEntity, GameLink, GameMetadata,
    GameProbe, GameProcessor, GameScripts, GameSource, GameSourceKind, GameStat, GameState,
    GameSyncKind, GameSyncState, GameVersion, InstallOrigin, InstalledExtension, KdfParams,
    KeptItem, KeptReason, Language, LaunchAction, LogoPin, LogoPosition, MediaOverride,
    MultiplayerMode, Os, OverlayBinding, OverlayRole, OverlayTextFile, Permission, PlayInterval,
    PlaytimeDay, PrefixTarget, ProcessorRecord, ProcessorSettings, ProcessorStatus, ProcessorTool,
    ProtectionInfo, Rating, RemoteAction, RemoteManifest, RemoteState, RemoteStatus, RomEntry,
    RuleSuggestion, RuleSuggestions, SaveLineageEntry, SavePathKind, SavePathRule, ScriptHook,
    ScriptShell, ScriptsSettings, SnapshotCategory, SteamFeatures, SteamworksInfo, StoreIdentity,
    StreamKind, TransferJob, TransferKind, TransferState, TransportId, TreeHash, UninstallCategory,
    UninstallItem, UninstallOptions, UninstallPlan, UninstallReport, UserDetails, UserDetailsError,
    VersionCheck, VersionSource, VersionVector,
};
pub use lapis_extensions::{
    CandidateArtwork, DaemonState, DiscoveredTag, ExitFuture, ExtensionError, GitHubReleases,
    KeyringSecretStore, LatestVersion, MemorySecretStore, OsRunner, Release, ReleaseAsset,
    ReleaseSource, ReleaseToken, RepoRef, SearchCandidate, SecretStore, SecretStoreError,
    SidecarConfig, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec, TagGroup,
    TagKind,
};
pub use lapis_launch::{
    EmulatorTemplate, ExitSummary, Hook, LaunchNotice, ProcessFuture, ProcessMark, ProcessRunner,
    ProcessSpec, ProcessorTrigger, RunningProcess, ScriptReport, ScriptScope, SuspendJournal,
    TokioRunner,
};
pub use lapis_saves::HostEnv;
pub use lapis_transfers::{
    AcquisitionContext, AcquisitionProvider, CancelSignal, Delivery, ProgressReporter,
    ProviderError, ProviderFuture, TransferConfig,
};
