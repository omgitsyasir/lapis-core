//! An open engine on its way to the caller of [`LapisEngine::open`].

use tokio::runtime::Handle;

use crate::{LapisEngine, StartupReport};

/// An open engine on its way to the caller of [`LapisEngine::open`]. Dropped unclaimed,
/// because that caller is gone, it shuts the engine down.
pub(crate) struct Opened {
    pub(crate) engine: LapisEngine,
    pub(crate) report: StartupReport,
    pub(crate) claimed: bool,
}

impl Opened {
    pub(crate) fn claim(mut self) -> (LapisEngine, StartupReport) {
        self.claimed = true;
        (self.engine.clone(), self.report.clone())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // Outside a runtime there is nothing left that could be running for the engine.
        if !self.claimed
            && let Ok(runtime) = Handle::try_current()
        {
            let engine = self.engine.clone();
            runtime.spawn(async move { engine.shutdown().await });
        }
    }
}
