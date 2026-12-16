//! What a [`GameLauncher`](crate::GameLauncher) is opened with.

use std::sync::Arc;
use std::time::Duration;

use lapis_saves::HostEnv;

use crate::{CompanionSource, PostExitSync, ProcessRunner};

#[derive(Debug, Clone)]
pub struct LauncherConfig {
    pub device_id: String,
    pub host: HostEnv,
    /// For scripts without their own; 60 s is a sensible value.
    pub hook_timeout: Duration,
    /// How often games an earlier engine started are checked on; 2 s is sensible.
    pub orphan_poll: Duration,
    /// How often a running game is noted as seen, which bounds what a later engine can get
    /// wrong about one that ended meanwhile; 60 s is sensible.
    pub heartbeat: Duration,
    /// Where games reach the host's IPC. When set, a native run is told it, along with a
    /// token of its own.
    pub ipc_endpoint: Option<String>,
    /// What runs beside each game that has a token; `None` for nothing.
    pub companions: Option<Arc<dyn CompanionSource>>,
    /// How long a companion has to exit by itself once its run has ended; 5 s is sensible.
    pub companion_grace: Duration,
    /// Runs the executable processor's tools; `None` is the game runner.
    pub tool_runner: Option<Arc<dyn ProcessRunner>>,
    /// Runs inside each run's clean-up, after the game's saves are recorded; `None` for
    /// nothing.
    pub post_exit_sync: Option<Arc<dyn PostExitSync>>,
    /// How long after the game's exit the clean-up waits for `post_exit_sync`; 10 s is
    /// sensible. What is not done by then carries on in the background.
    pub post_exit_sync_cap: Duration,
    /// The latest a companion lives after the game's exit, whatever the clean-up does; 15 s
    /// is sensible.
    pub companion_cap: Duration,
}
