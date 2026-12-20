//! The sidecar host: check the extension, make its data folder, start it, talk to it.

use std::fs;
use std::path::{Path, PathBuf, absolute};
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::ConnectivityState;
use lapis_transfers::{
    AcquisitionContext, CancelSignal, Delivery, ProgressReporter, ProviderError,
};
use tokio::sync::watch;

use crate::describe::{
    DescribeRequest, Description, MAX_DESCRIBE_LINE, describe_line, description,
};
use crate::process::{SidecarProcess, SidecarRunner, SpawnSpec, sidecar_env};
use crate::running::Running;
use crate::session::{drive, drive_as};
use crate::wire::{
    AcquireParams, PROTOCOL_VERSION, WireDepotVersion, WireInstalledVersion, acquire_line,
};
use crate::{ExtensionManager, PREPARE_TIMEOUT, SidecarTarget, config_file_path};

pub const DATA_FOLDER: &str = "extension-data";

/// What a start needs: the program, its data folder and its secrets (a JSON object).
pub(crate) type Prepared = (SidecarTarget, PathBuf, Option<String>);

#[derive(Debug, Clone, Copy)]
pub struct SidecarConfig {
    /// The longest a sidecar may write nothing before it is killed.
    pub idle_timeout: Duration,
    /// How long it has to answer `cancel`, and to exit after it has responded.
    pub cancel_grace: Duration,
    /// How long an overlay pack's `prepare` may take in all.
    pub prepare_timeout: Duration,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        Self {
            idle_timeout: Duration::from_secs(300),
            cancel_grace: Duration::from_secs(10),
            prepare_timeout: PREPARE_TIMEOUT,
        }
    }
}

/// Runs extensions as one process per operation. Permissions are not a sandbox.
#[derive(Debug)]
pub struct SidecarHost {
    manager: Arc<ExtensionManager>,
    runner: Arc<dyn SidecarRunner>,
    data_root: PathBuf,
    connectivity: watch::Receiver<ConnectivityState>,
    pub(crate) config: SidecarConfig,
    running: Running,
}

impl SidecarHost {
    /// Each extension keeps its own data in `{data_root}/extension-data/{id}`.
    pub fn new(
        manager: Arc<ExtensionManager>,
        runner: Arc<dyn SidecarRunner>,
        data_root: PathBuf,
        connectivity: watch::Receiver<ConnectivityState>,
        config: SidecarConfig,
    ) -> Self {
        Self {
            manager,
            runner,
            data_root,
            connectivity,
            config,
            running: Running::default(),
        }
    }

    /// Whether a sidecar process of extension `id` is alive right now.
    pub fn is_running(&self, id: &str) -> bool {
        self.running.is_running(id)
    }

    pub(crate) fn manager(&self) -> &ExtensionManager {
        &self.manager
    }

    pub(crate) fn manager_arc(&self) -> Arc<ExtensionManager> {
        Arc::clone(&self.manager)
    }

    pub(crate) fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub(crate) fn connectivity(&self) -> ConnectivityState {
        self.connectivity.borrow().clone()
    }

    /// Fetches a game's files with the extension that provides `capability_key`. Nothing is
    /// started unless that extension may run right now.
    pub async fn run_acquire(
        &self,
        capability_key: &str,
        context: AcquisitionContext,
    ) -> Result<Delivery, ProviderError> {
        let (target, data_dir, secrets) = self.prepare(capability_key).await?;
        not_cancelled(&context.cancel)?;

        let installed_version =
            context
                .installed_version
                .as_ref()
                .map(|version| WireInstalledVersion {
                    build_id: version.build_id.as_deref(),
                    branch: version.branch.as_deref(),
                    depots: version
                        .depots
                        .iter()
                        .map(|depot| WireDepotVersion {
                            depot_id: &depot.depot_id,
                            manifest_id: depot.manifest_id.as_deref(),
                        })
                        .collect(),
                });
        let delta = context.existing_install_dir.is_some();
        let request = acquire_line(&AcquireParams {
            protocol_version: PROTOCOL_VERSION,
            capability: capability_key,
            job_id: context.job_id.to_string(),
            canonical_id: &context.canonical_id,
            title: &context.title,
            staging_dir: &context.staging_dir,
            data_dir: &data_dir,
            driver_state: context.driver_state.as_deref(),
            attempt: context.attempt,
            mode: delta.then_some("delta"),
            existing_install_dir: context.existing_install_dir.as_deref(),
            installed_version,
        })
        .map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;

        drive(
            process,
            request,
            self.config,
            context.progress,
            context.cancel,
        )
        .await
    }

    /// Asks the extension that provides `capability_key` what it knows about a game. Nothing
    /// is started unless that extension may run right now. What it says is not to be trusted.
    pub async fn run_describe(
        &self,
        capability_key: &str,
        request: DescribeRequest,
        cancel: CancelSignal,
    ) -> Result<Description, ProviderError> {
        let (target, data_dir, secrets) = self.prepare(capability_key).await?;
        not_cancelled(&cancel)?;

        let line = describe_line(capability_key, &request, &data_dir)
            .map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;

        drive_as(
            process,
            line,
            self.config,
            // A description has no transfer to show progress or keep state for.
            ProgressReporter::default(),
            cancel,
            MAX_DESCRIBE_LINE,
            description,
        )
        .await
    }

    pub(crate) fn spawn(
        &self,
        target: SidecarTarget,
        data_dir: PathBuf,
        secrets: Option<String>,
    ) -> Result<Box<dyn SidecarProcess>, ProviderError> {
        self.spawn_as(target, data_dir, secrets, None)
    }

    /// [`spawn`](Self::spawn) for a long-lived sidecar: `kind` becomes `LAPIS_EXTENSION_KIND`.
    pub(crate) fn spawn_as(
        &self,
        target: SidecarTarget,
        data_dir: PathBuf,
        secrets: Option<String>,
        kind: Option<&str>,
    ) -> Result<Box<dyn SidecarProcess>, ProviderError> {
        let config_file = config_file_path(&data_dir);
        let env = sidecar_env(
            &target.extension_id,
            &data_dir,
            &config_file,
            secrets.as_deref(),
            kind,
            |name| std::env::var_os(name),
        );
        let process = self
            .runner
            .spawn(SpawnSpec {
                program: target.program,
                args: Vec::new(),
                cwd: data_dir,
                env,
            })
            .map_err(|e| failed("sidecar.spawn", e, true))?;
        Ok(self.running.track(&target.extension_id, process))
    }

    /// The checks that must pass before a spawn, the folder it runs in, with the
    /// extension's `.lapis/extension-config.json` written into it, and its secrets. A
    /// keychain that can't be read only leaves the secrets out (and warns once).
    pub(crate) async fn prepare(&self, capability_key: &str) -> Result<Prepared, ProviderError> {
        let manager = Arc::clone(&self.manager);
        let connectivity = self.connectivity();
        let key = capability_key.to_owned();
        let data_root = self.data_root.clone();
        tokio::task::spawn_blocking(move || {
            let target =
                manager
                    .sidecar_target(&key, &connectivity)
                    .map_err(|e| ProviderError {
                        action: Some("Enable the extension, then try again.".into()),
                        ..failed("extension.unusable", e, false)
                    })?;
            ready(&manager, &data_root, target)
        })
        .await
        .map_err(|e| failed("sidecar.spawn", e, true))?
    }
}

impl SidecarHost {
    /// The checks that must pass before a long-lived sidecar of the `Remote` or `Service` extension `id`
    /// starts, as [`prepare`](Self::prepare) does for a capability.
    pub(crate) async fn prepare_daemon(&self, id: &str) -> Result<Prepared, ProviderError> {
        let manager = Arc::clone(&self.manager);
        let connectivity = self.connectivity();
        let id = id.to_owned();
        let data_root = self.data_root.clone();
        tokio::task::spawn_blocking(move || {
            let target = manager
                .daemon_target(&id, &connectivity)
                .map_err(|e| ProviderError {
                    action: Some("Enable the extension, then try again.".into()),
                    ..failed("extension.unusable", e, false)
                })?;
            ready(&manager, &data_root, target)
        })
        .await
        .map_err(|e| failed("sidecar.spawn", e, true))?
    }
}

/// For a target that passed its checks: the folder it runs in, with the extension's
/// `.lapis/extension-config.json` written into it, and its secrets. Blocking.
pub(crate) fn ready(
    manager: &ExtensionManager,
    data_root: &Path,
    target: SidecarTarget,
) -> Result<Prepared, ProviderError> {
    let data_dir = data_folder(data_root, &target)?;
    manager
        .write_config_file(&target.extension_id, &data_dir)
        .map_err(|e| failed("sidecar.spawn", e, true))?;
    let secrets = manager
        .start_secrets(&target.extension_id)
        .map_err(|e| failed("sidecar.spawn", e, true))?;
    Ok((target, data_dir, secrets))
}

/// Creates the extension's data folder, which is never part of its package.
pub(crate) fn data_folder(
    data_root: &Path,
    target: &SidecarTarget,
) -> Result<PathBuf, ProviderError> {
    let unusable = |e: std::io::Error| failed("sidecar.spawn", e, true);
    let id = target.extension_id.to_lowercase();
    let data_dir = absolute(data_root.join(DATA_FOLDER).join(id)).map_err(unusable)?;
    if data_dir.starts_with(&target.package_folder) {
        let message = "the data folder would be inside the package";
        return Err(failed("sidecar.spawn", message, false));
    }
    fs::create_dir_all(&data_dir).map_err(unusable)?;
    Ok(data_dir)
}

pub(crate) fn not_cancelled(cancel: &CancelSignal) -> Result<(), ProviderError> {
    if cancel.is_cancelled() {
        let message = "cancelled before it started";
        return Err(failed("sidecar.cancelled", message, true));
    }
    Ok(())
}

pub(crate) fn failed(code: &str, message: impl ToString, retryable: bool) -> ProviderError {
    ProviderError {
        code: code.to_owned(),
        message: message.to_string(),
        retryable,
        action: None,
    }
}
