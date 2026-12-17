//! What a host needs from the crates underneath, re-exported unchanged from the crate root.

pub use lapis_domain::{
    Achievement, AchievementCounts, AchievementDefinition, AchievementProgress, AchievementRarity,
    AchievementSource, ActionKind, AgeRating, Arch, ArtworkImage, ArtworkKind, ArtworkSet,
    AvatarFormat, AvatarRef, CanonicalId, ChangeBatch, Compatibility, CompatibilityLevel,
    CompletionStatus, ConfigFileSwap, ConfigProfile, ConfigTarget, ConnectivityMode,
    ConnectivityState, ControllerSupport, Dataset, DeliveredContent, DepotRef, DeviceEntry,
    DeviceVisibility, Diagnostic, DiagnosticFilter, DiagnosticLevel, DiagnosticSource, DlcEntry,
    EffectiveDetails, EmulatorSaves, ExeCandidate, ExtensionKind, ExtensionLoadError,
    ExtensionSource, FeatureSource, GameCapabilities, GameEntity, GameLink, GameMetadata,
    GameProbe, GameProcessor, GameRef, GameScripts, GameSource, GameSourceKind, GameStat,
    GameState, GameSyncKind, GameSyncState, GameVersion, IdentitySettings, IdentitySettingsInput,
    InstallOrigin, InstalledExtension, KdfParams, KeptItem, KeptReason, Language, LaunchAction,
    LogoPin, LogoPosition, MediaOverride, MultiplayerMode, Os, OverlayBinding, OverlayRole,
    OverlayTextFile, Permission, PlayInterval, PlaytimeDay, PrefixTarget, PresencePayload,
    PresenceState, ProcessorRecord, ProcessorSettings, ProcessorStatus, ProcessorTool,
    ProfilePayload, ProtectionInfo, RareUnlock, Rating, RelaySettings, RemoteAction,
    RemoteManifest, RemoteState, RemoteStatus, RomEntry, RuleSuggestion, RuleSuggestions,
    SaveLineageEntry, SavePathKind, SavePathRule, ScriptHook, ScriptShell, ScriptsSettings,
    SnapshotCategory, StatsGame, StatsPayload, SteamFeatures, SteamworksInfo, StoreIdRef,
    StoreIdentity, StreamKind, TransferJob, TransferKind, TransferState, TransportId, TreeHash,
    UninstallCategory, UninstallItem, UninstallOptions, UninstallPlan, UninstallReport,
    UserDetails, UserDetailsError, UserId, VersionCheck, VersionSource, VersionVector,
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
