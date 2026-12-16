//! What opening found, and what the extensions offer, in serializable form.

use std::path::PathBuf;

use lapis_domain::{ExtensionLoadError, InstalledExtension, OverlayRole, Permission};
use lapis_extensions::{BundledOutcome, CapabilityDescriptor, ExtensionConfig, Registry};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupReport {
    /// The id this engine records sessions and saves under.
    pub device_id: String,
    /// Marks this engine's log entries.
    pub run_id: Uuid,
    pub transfers: TransferRecovery,
    pub launches: LaunchRecovery,
    pub extension_errors: Vec<ExtensionLoadError>,
    /// What installing `EngineConfig::bundled_extensions_dir` did.
    pub bundled: BundledReport,
}

/// The bundled extensions installed or updated on open, by id, and the zips that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledReport {
    pub installed: Vec<String>,
    pub updated: Vec<String>,
    pub failed: Vec<BundledFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledFailure {
    /// The zip's file name.
    pub file: String,
    pub reason: String,
}

impl From<BundledOutcome> for BundledReport {
    fn from(outcome: BundledOutcome) -> Self {
        Self {
            installed: outcome.installed,
            updated: outcome.updated,
            failed: outcome
                .failed
                .into_iter()
                .map(|(file, reason)| BundledFailure { file, reason })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRecovery {
    pub interrupted: Vec<Uuid>,
    pub committed: Vec<Uuid>,
    /// Installs that could not be finished.
    pub failed: Vec<FailedCommit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedCommit {
    pub id: Uuid,
    pub reason: String,
}

impl From<lapis_transfers::RecoveryReport> for TransferRecovery {
    fn from(report: lapis_transfers::RecoveryReport) -> Self {
        Self {
            interrupted: report.interrupted,
            committed: report.committed,
            failed: report
                .failed
                .into_iter()
                .map(|(id, reason)| FailedCommit { id, reason })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRecovery {
    pub still_running: Vec<Uuid>,
    /// Session ids, closed without being counted.
    pub abandoned_sessions: Vec<Uuid>,
    /// Session ids, ended at an estimated time and counted.
    pub estimated_sessions: Vec<Uuid>,
    pub released_games: Vec<Uuid>,
    pub restored_profiles: Vec<Uuid>,
    /// Games whose processes were left suspended and have been resumed.
    pub resumed: Vec<Uuid>,
    /// Games an earlier engine's overlays have been taken off.
    pub stripped_overlays: Vec<Uuid>,
    /// Games whose interrupted uninstall has been completed.
    pub finished_uninstalls: Vec<Uuid>,
    /// Games whose uninstall was dropped before it had deleted anything.
    pub cancelled_uninstalls: Vec<Uuid>,
    pub failed: Vec<FailedRecovery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedRecovery {
    /// `None` when it isn't about one game.
    pub game_id: Option<Uuid>,
    pub reason: String,
}

impl From<lapis_launch::RecoveryReport> for LaunchRecovery {
    fn from(report: lapis_launch::RecoveryReport) -> Self {
        Self {
            still_running: report.still_running,
            abandoned_sessions: report.abandoned_sessions,
            estimated_sessions: report.estimated_sessions,
            released_games: report.released_games,
            restored_profiles: report.restored_profiles,
            resumed: report.resumed,
            stripped_overlays: report.stripped_overlays,
            finished_uninstalls: report.finished_uninstalls,
            cancelled_uninstalls: report.cancelled_uninstalls,
            failed: report
                .failed
                .into_iter()
                .map(|f| FailedRecovery {
                    game_id: f.game_id,
                    reason: f.reason,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsOverview {
    pub extensions: Vec<InstalledExtension>,
    pub errors: Vec<ExtensionLoadError>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryDto {
    pub acquisition: Vec<CapabilityDto>,
    pub overlay: Vec<CapabilityDto>,
    pub metadata: Vec<CapabilityDto>,
    pub companion: Vec<CapabilityDto>,
    /// Listed, not run yet.
    pub remote: Vec<CapabilityDto>,
    /// Listed, not run yet.
    pub service: Vec<CapabilityDto>,
    pub conflicts: Vec<ConflictDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityDto {
    pub extension_id: String,
    pub version: String,
    /// The package's version folder.
    pub folder: PathBuf,
    /// `<kind prefix>:<key>`.
    pub key: String,
    pub permissions: Vec<Permission>,
    /// Relative to `folder`.
    pub entry_points: Vec<String>,
    /// An overlay pack's role, `patch` when its manifest names none; absent for other kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<OverlayRole>,
    /// The canonical-id namespace an overlay pack declares it emulates, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emulates: Option<String>,
    /// Whether an overlay pack runs its `prepare` step before launch (`false` when its
    /// manifest doesn't say); absent for other kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepare: Option<bool>,
    /// Whether a failed `prepare` of an overlay pack only warns; absent for other kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepare_optional: Option<bool>,
}

/// An extension's config schema and its effective config.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionConfigDto {
    /// The manifest's `configSchema`; `null` when it declares none.
    pub schema: Option<serde_json::Value>,
    /// The stored config with the schema's defaults filled in and secrets left out; `{}`
    /// when there is none.
    pub value: serde_json::Value,
    /// The JSON pointers of the secrets stored in the keychain (like `/webApiKey`), sorted;
    /// their values are never returned. `[]` without secret fields or when the keychain
    /// can't be read.
    pub secrets_set: Vec<String>,
    /// `false` when the schema declares a secret and the keychain couldn't be read.
    pub secret_store_available: bool,
}

impl From<ExtensionConfig> for ExtensionConfigDto {
    fn from(config: ExtensionConfig) -> Self {
        Self {
            schema: config.schema,
            value: config.value,
            secrets_set: config.secrets_set,
            secret_store_available: config.secret_store_available,
        }
    }
}

/// Two extensions claimed one key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictDto {
    pub key: String,
    pub winner: String,
    pub ignored: String,
}

impl From<CapabilityDescriptor> for CapabilityDto {
    fn from(d: CapabilityDescriptor) -> Self {
        Self {
            extension_id: d.extension_id,
            version: d.version,
            folder: d.folder,
            key: d.key,
            permissions: d.permissions,
            entry_points: d.entry_points,
            role: d.overlay_role,
            emulates: d.emulates,
            prepare: d.prepare,
            prepare_optional: d.prepare_optional,
        }
    }
}

impl From<Registry> for RegistryDto {
    fn from(registry: Registry) -> Self {
        let list = |found: Vec<CapabilityDescriptor>| found.into_iter().map(Into::into).collect();
        Self {
            acquisition: list(registry.acquisition),
            overlay: list(registry.overlay),
            metadata: list(registry.metadata),
            companion: list(registry.companion),
            remote: list(registry.remote),
            service: list(registry.service),
            conflicts: registry
                .conflicts
                .into_iter()
                .map(|c| ConflictDto {
                    key: c.key,
                    winner: c.winner,
                    ignored: c.ignored,
                })
                .collect(),
        }
    }
}
