//! `search` and `discover`: the same process model as `describe`, and answers as untrusted.

use lapis_transfers::{CancelSignal, ProgressReporter, ProviderError};

use crate::host::{SidecarHost, failed, not_cancelled};
use crate::search::{
    DiscoverMode, DiscoverRequest, Discovery, MAX_SEARCH_LINE, SearchCandidate, SearchRequest,
    candidates, discover_line, search_line, tag_groups,
};
use crate::search_check::{sanitize_candidates, sanitize_groups};
use crate::session::drive_as;

const METADATA: &str = "metadata:";

impl SidecarHost {
    /// Asks the extension that provides `capability_key` (`metadata:<namespace>`) for games
    /// matching a query. Nothing is started unless that extension may run right now.
    pub async fn run_search(
        &self,
        capability_key: &str,
        request: SearchRequest,
        cancel: CancelSignal,
    ) -> Result<Vec<SearchCandidate>, ProviderError> {
        let namespace = namespace_of(capability_key)?;
        let (target, data_dir, secrets) = self.prepare(capability_key).await?;
        not_cancelled(&cancel)?;

        let line = search_line(capability_key, &request, &data_dir)
            .map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;
        let raw = drive_as(
            process,
            line,
            self.config,
            ProgressReporter::default(),
            cancel,
            MAX_SEARCH_LINE,
            candidates,
        )
        .await?;
        Ok(sanitize_candidates(raw, namespace, request.limit))
    }

    /// Asks for the provider's tag groups, or for the games of one tag. Same checks as
    /// [`run_search`](Self::run_search).
    pub async fn run_discover(
        &self,
        capability_key: &str,
        request: DiscoverRequest,
        cancel: CancelSignal,
    ) -> Result<Discovery, ProviderError> {
        let namespace = namespace_of(capability_key)?;
        let (target, data_dir, secrets) = self.prepare(capability_key).await?;
        not_cancelled(&cancel)?;

        let line = discover_line(capability_key, &request, &data_dir)
            .map_err(|e| failed("sidecar.spawn", e, false))?;
        let process = self.spawn(target, data_dir, secrets)?;
        let progress = ProgressReporter::default();
        match request.mode {
            DiscoverMode::Tags => {
                let raw = drive_as(
                    process,
                    line,
                    self.config,
                    progress,
                    cancel,
                    MAX_SEARCH_LINE,
                    tag_groups,
                )
                .await?;
                Ok(Discovery::Tags(sanitize_groups(raw)))
            }
            DiscoverMode::ByTag { limit, .. } => {
                let raw = drive_as(
                    process,
                    line,
                    self.config,
                    progress,
                    cancel,
                    MAX_SEARCH_LINE,
                    candidates,
                )
                .await?;
                Ok(Discovery::Candidates(sanitize_candidates(
                    raw, namespace, limit,
                )))
            }
        }
    }
}

/// The namespace a `metadata:<namespace>` key serves.
pub(crate) fn namespace_of(capability_key: &str) -> Result<&str, ProviderError> {
    capability_key
        .strip_prefix(METADATA)
        .filter(|namespace| !namespace.is_empty())
        .ok_or_else(|| failed("sidecar.spawn", "not a metadata capability", false))
}
