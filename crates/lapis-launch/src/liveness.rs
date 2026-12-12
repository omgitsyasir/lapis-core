//! Whether a recorded process is still the one running.

use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

/// When the live process `pid` started, in unix seconds. `None` when it isn't running.
pub(crate) fn start_time(pid: u32) -> Option<u64> {
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    let process = system.process(pid)?;
    let gone = matches!(
        process.status(),
        ProcessStatus::Zombie | ProcessStatus::Dead
    );
    (!gone).then(|| process.start_time())
}

/// A different start time means the PID has been reused.
pub(crate) fn is_alive(pid: u32, recorded_start: Option<u64>) -> bool {
    start_time(pid).is_some_and(|actual| recorded_start.is_none_or(|recorded| recorded == actual))
}
