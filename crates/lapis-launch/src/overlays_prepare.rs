//! Running each bound pack's `prepare` before any pack goes on, and cleaning up after.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lapis_domain::OverlayBinding;
use lapis_fs::OverlayFile;
use uuid::Uuid;

use crate::launcher::Engine;
use crate::overlays::{PrepareRequest, refused};
use crate::{LaunchNotice, Result};

/// What the bindings' prepares made so far.
#[derive(Debug, Default)]
pub(crate) struct Staged {
    /// One list per binding, in their order.
    pub files: Vec<Vec<OverlayFile>>,
    /// To remove when the launch no longer needs them.
    pub dirs: Vec<PathBuf>,
}

/// Prepares each binding in order. A refusal stops here, before anything is applied; a
/// skipped prepare becomes an [`LaunchNotice::OverlayPrepareSkipped`].
pub(crate) async fn prepare_all(
    engine: &Arc<Engine>,
    game_id: Uuid,
    install_dir: &Path,
    bindings: &[OverlayBinding],
    staged: &mut Staged,
    notices: &mut Vec<LaunchNotice>,
) -> Result<()> {
    for binding in bindings {
        let request = PrepareRequest {
            game_id,
            install_dir,
            binding,
        };
        let outcome = engine
            .overlays
            .prepare(request)
            .await
            .map_err(|refusal| refused(binding, refusal))?;
        staged.dirs.extend(outcome.staging_dir);
        if let Some(skipped) = outcome.skipped {
            notices.push(LaunchNotice::OverlayPrepareSkipped {
                extension_id: binding.extension_id.clone(),
                code: skipped.code.to_owned(),
                reason: skipped.message,
            });
        }
        staged.files.push(outcome.files);
    }
    Ok(())
}

/// Best effort: a staging folder left behind is wiped before the next prepare.
pub(crate) async fn remove_staging(engine: &Arc<Engine>, dirs: Vec<PathBuf>) {
    if dirs.is_empty() {
        return;
    }
    let _ = engine
        .blocking(move |_| {
            for dir in &dirs {
                let _ = std::fs::remove_dir_all(dir);
            }
            Ok(())
        })
        .await;
}
