//! The HUD companion as the launcher asks for it, taken from the installed extensions.

use std::path::PathBuf;
use std::sync::Arc;

use lapis_domain::{ConnectivityState, DiagnosticLevel, DiagnosticSource, NewDiagnostic};
use lapis_extensions::{CONFIG_FILE, ExtensionManager};
use lapis_launch::{CompanionProgram, CompanionSource};
use tokio::sync::watch;
use uuid::Uuid;

use crate::diagnostics::entry;

#[derive(Debug)]
pub(crate) struct Companions {
    pub manager: Arc<ExtensionManager>,
    pub connectivity: watch::Receiver<ConnectivityState>,
    pub data_dir: PathBuf,
}

impl Companions {
    fn connectivity(&self) -> ConnectivityState {
        self.connectivity.borrow().clone()
    }
}

impl CompanionSource for Companions {
    fn installed(&self) -> bool {
        self.manager.companion_installed(&self.connectivity())
    }

    fn resolve(&self) -> Result<Option<CompanionProgram>, String> {
        let found = self
            .manager
            .companion_target(&self.connectivity(), &self.data_dir)
            .map_err(|error| error.to_string())?;
        Ok(found.map(|(target, data_dir)| CompanionProgram {
            extension_id: target.extension_id,
            program: target.program,
            config_file: data_dir.join(CONFIG_FILE),
            data_dir,
        }))
    }
}

/// The log entry of a companion that didn't start.
pub(crate) fn failure(game_id: Uuid, reason: String) -> NewDiagnostic {
    entry(
        DiagnosticLevel::Warning,
        DiagnosticSource::Launch,
        "companion.failed",
        reason,
        Some(game_id),
    )
}

#[cfg(test)]
#[path = "companion_tests.rs"]
mod tests;
