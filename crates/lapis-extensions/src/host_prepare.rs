//! Running an overlay pack's `prepare` before a launch.

use lapis_transfers::{CancelSignal, ProgressReporter, ProviderError};

use crate::host::{failed, ready};
use crate::prepare::{MAX_PREPARE_LINE, PrepareRequest, prepare_line, prepared_files};
use crate::session::drive_as;
use crate::{SidecarHost, SidecarTarget};

impl SidecarHost {
    /// Runs `prepare` with the pack's program (from
    /// [`prepare_plan`](crate::ExtensionManager::prepare_plan)) and returns the files it
    /// staged, as it named them: they are not checked yet. One request per process; the
    /// whole run, process tree included, is bounded by `prepare_timeout`
    /// (`sidecar.timedOut`).
    pub async fn run_prepare(
        &self,
        target: SidecarTarget,
        request: PrepareRequest,
    ) -> Result<Vec<String>, ProviderError> {
        let manager = self.manager_arc();
        let data_root = self.data_root().to_path_buf();
        let (target, data_dir, secrets) =
            tokio::task::spawn_blocking(move || ready(&manager, &data_root, target))
                .await
                .map_err(|e| failed("sidecar.spawn", e, true))??;

        let line =
            prepare_line(&request, &data_dir).map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;
        // Nothing cancels a prepare but its timeout; the sender lives as long as the run.
        let (_cancel, signal) = CancelSignal::new();
        let run = drive_as(
            process,
            line,
            self.config,
            ProgressReporter::default(),
            signal,
            MAX_PREPARE_LINE,
            prepared_files,
        );
        // Dropping the run on time-out kills the process tree.
        match tokio::time::timeout(self.config.prepare_timeout, run).await {
            Ok(outcome) => outcome,
            Err(_) => {
                let message = format!(
                    "prepare took longer than {} s",
                    self.config.prepare_timeout.as_secs_f32()
                );
                Err(failed("sidecar.timedOut", message, false))
            }
        }
    }
}
