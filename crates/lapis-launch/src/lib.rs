//! Launching games. [`GameLauncher`] claims the game, applies the overlay guard, saves and
//! config profile, runs the hooks, supervises the process and undoes it all afterwards, or
//! on the next start if the engine stopped first.

mod command;
mod control;
mod emulator;
mod error;
mod identity;
mod kill_tree;
mod launcher;
mod liveness;
mod orphans;
mod postexit;
mod prelaunch;
#[cfg(any(target_os = "linux", test))]
mod proc_stat;
mod process;
mod recovery;
mod request;
mod save_ops;
mod scripts;
mod select;
mod supervise;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use emulator::{EmulatorTemplate, emulator_setting_key};
pub use error::{LaunchError, LaunchFailure, Result};
pub use identity::store_identity_key;
pub use launcher::{GameLauncher, LaunchHandle, LauncherConfig};
pub use process::{ProcessFuture, ProcessRunner, ProcessSpec, RunningProcess, TokioRunner};
pub use recovery::{RecoveryFailure, RecoveryReport};
pub use request::{Compat, ExitSummary, Hook, LaunchEvent, LaunchNotice, LaunchRequest};
