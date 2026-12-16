//! Launching games. [`GameLauncher`] claims the game, applies the overlay guard, saves,
//! config profile and overlay packs, runs the hooks, supervises the process and undoes it
//! all afterwards, or on the next start if the engine stopped first. A running game can be suspended and
//! resumed; what is frozen is journaled first, so that no stop leaves it that way.

mod command;
mod companion;
mod control;
mod emulator;
mod emulator_saves;
mod error;
mod estimate;
mod flush;
mod forget;
mod identity;
mod ipc;
mod kill_tree;
mod launch_config;
mod launcher;
mod liveness;
mod orphans;
mod overlays;
mod overlays_prepare;
mod post_exit_sync;
mod postexit;
mod prelaunch;
mod process;
mod process_tree;
mod processor;
mod recovery;
mod request;
mod run_attributes;
mod run_context;
mod run_pids;
mod save_ops;
mod script_file;
mod script_plan;
mod script_test;
mod scripts;
mod select;
mod state;
mod supervise;
mod suspend;
mod suspend_tree;
mod uninstall;
mod uninstall_guard;
mod uninstall_items;
mod uninstall_plan;
mod uninstall_run;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use companion::{CompanionProgram, CompanionSource};
pub use emulator::{EmulatorTemplate, emulator_setting_key};
pub use emulator_saves::emulator_save_dir;
pub use error::{LaunchError, LaunchFailure, Result};
pub use flush::{FlushOutcome, FlushSkip};
pub use identity::{game_identity_key, store_identity_key};
pub use ipc::IpcToken;
pub use launch_config::LauncherConfig;
pub use launcher::{GameLauncher, LaunchHandle};
pub use overlays::{OverlayApplier, OverlayRefusal, PrepareFuture, PrepareOutcome, PrepareRequest};
pub use post_exit_sync::{PostExitFuture, PostExitSync};
pub use process::{
    OutputCapture, ProcessFuture, ProcessMark, ProcessRunner, ProcessSpec, RunningProcess,
    SuspendJournal, TokioRunner,
};
pub use processor::{ProcessorTrigger, clear_exe_cache};
pub use recovery::{RecoveryFailure, RecoveryReport};
pub use request::{Compat, ExitSummary, Hook, LaunchEvent, LaunchNotice, LaunchRequest};
pub use run_attributes::LiveRun;
pub use save_ops::FastForward;
pub use script_plan::ScriptScope;
pub use scripts::ScriptReport;
