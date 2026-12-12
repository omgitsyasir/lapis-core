//! Whether a recorded process is still the one running.

use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

/// Tells the live process `pid` from any other that has had that PID. It is only good for
/// comparing: what it counts differs between platforms. `None` when the process isn't running.
pub(crate) fn start_mark(pid: u32) -> Option<u64> {
    let id = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[id]),
        true,
        ProcessRefreshKind::nothing(),
    );
    live_mark(system.process(id)?)
}

/// [`start_mark`] of a process already looked up.
pub(crate) fn live_mark(process: &Process) -> Option<u64> {
    let gone = matches!(
        process.status(),
        ProcessStatus::Zombie | ProcessStatus::Dead
    );
    if gone { None } else { mark_of(process) }
}

/// `sysinfo`'s start time moves with the wall clock here, see [`lapis_proc`].
#[cfg(target_os = "linux")]
fn mark_of(process: &Process) -> Option<u64> {
    lapis_proc::linux_start_mark(process.pid().as_u32())
}

/// Elsewhere the start time is fixed when the process is created.
#[cfg(not(target_os = "linux"))]
fn mark_of(process: &Process) -> Option<u64> {
    Some(process.start_time())
}

/// A different mark means the PID has been reused.
pub(crate) fn is_alive(pid: u32, recorded: Option<u64>) -> bool {
    start_mark(pid).is_some_and(|actual| recorded.is_none_or(|recorded| recorded == actual))
}
