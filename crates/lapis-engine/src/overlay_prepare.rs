//! An overlay pack's `prepare` before a launch: a fresh staging folder, the sidecar run,
//! and the checks on what it staged.

use std::fs;
use std::path::{Path, absolute};
use std::sync::Arc;

use lapis_extensions::{
    ExtensionError, MAX_PREPARED_BYTES, PreparePlan, PreparedFile, collect_prepared,
};
use lapis_fs::{OverlayFile, OverlaySource};
use lapis_launch::{OverlayRefusal, PrepareOutcome, PrepareRequest};
use lapis_transfers::ProviderError;

use crate::overlay_prepare_params::prepare_request;
use crate::overlays::{ManagerOverlays, refusal};

/// Below the data folder: `<game id>/<extension id, lowercased>`, emptied before each run.
const STAGING_FOLDER: &str = "overlay-staging";
const PREPARE_FAILED: &str = "overlay.prepareFailed";

type Refused<T> = Result<T, OverlayRefusal>;

impl ManagerOverlays {
    /// Plans the binding's `prepare`, runs it and checks its files. A failure of a pack
    /// that sets `prepareOptional` comes back as `skipped`; a failure of its plan (the pack
    /// disabled, damaged, or a target of no matching arch) is always a refusal.
    pub(crate) async fn run_prepare(&self, request: PrepareRequest<'_>) -> Refused<PrepareOutcome> {
        let manager = Arc::clone(&self.manager);
        let id = request.binding.extension_id.clone();
        let root = request.install_dir.to_path_buf();
        let plan = crate::blocking_count::spawn(move || manager.prepare_plan(&id, &root))
            .await
            .map_err(failed)?
            .map_err(refusal)?;
        let Some(plan) = plan else {
            return Ok(PrepareOutcome::default());
        };
        let staging = absolute(
            self.data_dir
                .join(STAGING_FOLDER)
                .join(request.game_id.to_string())
                .join(plan.target.extension_id.to_lowercase()),
        )
        .map_err(failed)?;
        let optional = plan.optional;
        match self.staged(request, plan, &staging).await {
            Ok(files) => Ok(PrepareOutcome {
                files,
                staging_dir: Some(staging),
                skipped: None,
            }),
            Err(refused) if optional => Ok(PrepareOutcome {
                files: Vec::new(),
                staging_dir: Some(staging),
                skipped: Some(refused),
            }),
            Err(refused) => {
                let _ = crate::blocking_count::spawn(move || fs::remove_dir_all(staging)).await;
                Err(refused)
            }
        }
    }

    async fn staged(
        &self,
        request: PrepareRequest<'_>,
        plan: PreparePlan,
        staging: &Path,
    ) -> Refused<Vec<OverlayFile>> {
        let (store, game_id) = (Arc::clone(&self.store), request.game_id);
        let data_dir = self.data_dir.clone();
        let (install_dir, dir) = (request.install_dir.to_path_buf(), staging.to_path_buf());
        let target_dirs = plan.target_dirs.clone();
        let params = crate::blocking_count::spawn(move || {
            empty_folder(&dir)?;
            prepare_request(&store, &data_dir, game_id, &install_dir, &dir, target_dirs)
        })
        .await
        .map_err(failed)??;

        let files = self
            .sidecars
            .run_prepare(plan.target, params)
            .await
            .map_err(sidecar_failed)?;

        let (dir, target_dirs) = (staging.to_path_buf(), plan.target_dirs);
        let collected = crate::blocking_count::spawn(move || {
            collect_prepared(&dir, &target_dirs, &files, MAX_PREPARED_BYTES)
        })
        .await
        .map_err(failed)?
        .map_err(refusal)?;
        Ok(collected
            .into_iter()
            .map(|file| OverlayFile {
                path: file.path,
                source: OverlaySource::File(file.source),
            })
            .collect())
    }
}

/// The prepared files with their size and hash as they are now.
pub(crate) fn hashed(files: &[OverlayFile]) -> Refused<Vec<PreparedFile>> {
    files
        .iter()
        .map(|file| {
            let OverlaySource::File(source) = &file.source else {
                return Err(failed("a prepared file is not in the staging folder"));
            };
            let (size, blake3) = lapis_fs::hash_file(source)
                .map_err(|e| refusal(ExtensionError::PrepareFailed(e.to_string())))?;
            Ok(PreparedFile {
                path: file.path.clone(),
                source: source.clone(),
                size,
                blake3,
            })
        })
        .collect()
}

/// Removes whatever an earlier run left in `dir` and creates it empty.
fn empty_folder(dir: &Path) -> Refused<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed(e)),
        _ => {}
    }
    fs::create_dir_all(dir).map_err(failed)
}

fn sidecar_failed(error: ProviderError) -> OverlayRefusal {
    failed(format!("{}: {}", error.code, error.message))
}

fn failed(reason: impl ToString) -> OverlayRefusal {
    OverlayRefusal {
        code: PREPARE_FAILED,
        message: format!("the overlay's prepare failed: {}", reason.to_string()),
    }
}

#[cfg(test)]
#[path = "overlay_prepare_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "overlay_prepare_support_tests.rs"]
pub(crate) mod support;
