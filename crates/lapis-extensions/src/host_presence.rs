//! `presenceText`: the same process model as `describe`, and an answer that is untrusted.

use lapis_domain::PresenceText;
use lapis_transfers::{CancelSignal, ProgressReporter, ProviderError};

use crate::host::{SidecarHost, failed, not_cancelled};
use crate::presence_wire::{MAX_PRESENCE_LINE, PresenceTextRequest, presence, presence_line};
use crate::session::drive_as;

impl SidecarHost {
    /// Asks the extension that provides `capability_key` (`metadata:<namespace>`) for the
    /// texts it has for a game in a language (Since 0.1.0-beta.10). Nothing is started unless
    /// that extension may run right now. A provider that does not know the method fails with
    /// `sidecar.unsupported`; an answer that breaks a limit is an empty one, not a failure.
    pub async fn run_presence_text(
        &self,
        capability_key: &str,
        request: PresenceTextRequest,
        cancel: CancelSignal,
    ) -> Result<PresenceText, ProviderError> {
        let (target, data_dir, secrets) = self.prepare(capability_key).await?;
        not_cancelled(&cancel)?;

        let line = presence_line(capability_key, &request, &data_dir)
            .map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;
        drive_as(
            process,
            line,
            self.config,
            ProgressReporter::default(),
            cancel,
            MAX_PRESENCE_LINE,
            presence,
        )
        .await
    }
}
