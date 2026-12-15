//! `version`: the same process model as `search`, and an answer treated as untrusted.

use lapis_transfers::{CancelSignal, ProgressReporter, ProviderError};

use crate::host::{SidecarHost, failed, not_cancelled};
use crate::host_search::namespace_of;
use crate::session::drive_as;
use crate::version::{LatestVersion, MAX_VERSION_LINE, VersionRequest, latest, version_line};

impl SidecarHost {
    /// Asks the extension that provides `capability_key` (`metadata:<namespace>`) for the
    /// latest build of a game of that namespace. Nothing is started unless that extension may
    /// run right now; one process per call, never reused.
    pub async fn run_version(
        &self,
        capability_key: &str,
        request: VersionRequest,
        cancel: CancelSignal,
    ) -> Result<LatestVersion, ProviderError> {
        let namespace = namespace_of(capability_key)?;
        if request.canonical_id.namespace() != namespace {
            return Err(failed(
                "sidecar.spawn",
                "the game is not of the provider's namespace",
                false,
            ));
        }
        let (target, data_dir, secrets) = self.prepare(capability_key).await?;
        not_cancelled(&cancel)?;

        let line = version_line(capability_key, &request, &data_dir)
            .map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;
        drive_as(
            process,
            line,
            self.config,
            ProgressReporter::default(),
            cancel,
            MAX_VERSION_LINE,
            latest,
        )
        .await
    }
}
